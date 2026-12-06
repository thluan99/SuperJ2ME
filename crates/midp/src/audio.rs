use std::any::Any;
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use rodio::{OutputStream, Sink, Source};
use superj2me_cldc::io::InputStreamPayload;
use superj2me_vm::Vm;
use superj2me_vm::heap::NativePayload;
use superj2me_vm::value::Value;
use crate::state::MidpState;

#[derive(Debug, Clone)]
pub enum AudioFormat {
    Wav(Vec<u8>),
    Midi(Vec<MidiEvent>),
    Unknown,
}

#[derive(Debug, Clone)]
pub struct MidiEvent {
    pub time_sec: f32,
    pub note: u8,
    pub velocity: u8,
    pub on: bool,
}

enum AudioCmd {
    Play {
        player_id: u32,
        format: AudioFormat,
        loop_count: i32,
        volume: f32,
    },
    Stop {
        player_id: u32,
    },
    SetVolume {
        player_id: u32,
        volume: f32,
    },
    SetMuted(bool),
    PlayTone {
        note: i32,
        duration_ms: i32,
        volume: i32,
    },
    Shutdown,
}

pub struct AudioManager {
    tx: mpsc::Sender<AudioCmd>,
    next_id: u32,
    pub muted: bool,
}

impl Default for AudioManager {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioManager {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel::<AudioCmd>();
        thread::spawn(move || {
            let Ok((_stream, handle)) = OutputStream::try_default() else {
                // No audio device available; drain commands silently.
                while let Ok(cmd) = rx.recv() {
                    if matches!(cmd, AudioCmd::Shutdown) {
                        break;
                    }
                }
                return;
            };

            let mut sinks: HashMap<u32, (Sink, f32)> = HashMap::new();
            let mut muted = false;

            while let Ok(cmd) = rx.recv() {
                match cmd {
                    AudioCmd::Shutdown => break,
                    AudioCmd::SetMuted(m) => {
                        muted = m;
                        for (sink, vol) in sinks.values() {
                            sink.set_volume(if muted { 0.0 } else { *vol });
                        }
                    }
                    AudioCmd::SetVolume { player_id, volume } => {
                        if let Some((sink, vol)) = sinks.get_mut(&player_id) {
                            *vol = volume;
                            sink.set_volume(if muted { 0.0 } else { volume });
                        }
                    }
                    AudioCmd::Stop { player_id } => {
                        if let Some((sink, _)) = sinks.remove(&player_id) {
                            sink.stop();
                        }
                    }
                    AudioCmd::Play {
                        player_id,
                        format,
                        loop_count,
                        volume,
                    } => {
                        if let Some((old, _)) = sinks.remove(&player_id) {
                            old.stop();
                        }
                        if let Ok(sink) = Sink::try_new(&handle) {
                            sink.set_volume(if muted { 0.0 } else { volume });
                            match format {
                                AudioFormat::Wav(bytes) => {
                                    if let Ok(dec) = rodio::Decoder::new(Cursor::new(bytes)) {
                                        if loop_count < 0 {
                                            sink.append(dec.repeat_infinite());
                                        } else {
                                            sink.append(dec);
                                        }
                                    }
                                }
                                AudioFormat::Midi(events) => {
                                    if !events.is_empty() {
                                        let synth = MidiSynthSource::new(events, loop_count < 0);
                                        sink.append(synth);
                                    }
                                }
                                AudioFormat::Unknown => {}
                            }
                            sinks.insert(player_id, (sink, volume));
                        }
                    }
                    AudioCmd::PlayTone {
                        note,
                        duration_ms,
                        volume,
                    } => {
                        if !muted && duration_ms > 0 {
                            let freq = 440.0 * 2.0f32.powf((note as f32 - 69.0) / 12.0);
                            if let Ok(sink) = Sink::try_new(&handle) {
                                sink.set_volume((volume.clamp(0, 100) as f32) / 100.0);
                                let src = rodio::source::SineWave::new(freq)
                                    .take_duration(Duration::from_millis(duration_ms as u64))
                                    .amplify(0.25);
                                sink.append(src);
                                sink.detach();
                            }
                        }
                    }
                }
            }
        });

        Self {
            tx,
            next_id: 1,
            muted: false,
        }
    }

    pub fn alloc_player_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        let _ = self.tx.send(AudioCmd::SetMuted(muted));
    }

    pub fn play(&self, player_id: u32, format: AudioFormat, loop_count: i32, volume: f32) {
        let _ = self.tx.send(AudioCmd::Play {
            player_id,
            format,
            loop_count,
            volume,
        });
    }

    pub fn stop(&self, player_id: u32) {
        let _ = self.tx.send(AudioCmd::Stop { player_id });
    }

    pub fn set_volume(&self, player_id: u32, volume: f32) {
        let _ = self.tx.send(AudioCmd::SetVolume { player_id, volume });
    }

    pub fn play_tone(&self, note: i32, duration_ms: i32, volume: i32) {
        let _ = self.tx.send(AudioCmd::PlayTone {
            note,
            duration_ms,
            volume,
        });
    }
}

impl Drop for AudioManager {
    fn drop(&mut self) {
        let _ = self.tx.send(AudioCmd::Shutdown);
    }
}

pub struct PlayerPayload {
    pub id: u32,
    pub format: AudioFormat,
    pub loop_count: i32,
    pub volume: f32,
    pub state: i32, // UNREALIZED=100, REALIZED=200, PREFETCHED=300, STARTED=400, CLOSED=0
}

impl NativePayload for PlayerPayload {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

pub fn register_media(vm: &mut Vm) {
    let n = &mut vm.natives;

    n.register(
        "javax/microedition/media/Manager",
        "createPlayer",
        "(Ljava/io/InputStream;Ljava/lang/String;)Ljavax/microedition/media/Player;",
        |vm, args| {
            let stream_id = args[0].as_non_null_ref()?;
            let raw = vm
                .heap
                .get_native::<InputStreamPayload>(stream_id)
                .map(|s| s.data[s.pos..].to_vec())
                .unwrap_or_default();
            let format = detect_audio_format(&raw);
            let pid = vm
                .host_data_mut::<MidpState>()
                .map(|s| s.audio.alloc_player_id())
                .unwrap_or(1);
            let id = vm.heap.alloc_native(
                "javax/microedition/media/Player",
                PlayerPayload {
                    id: pid,
                    format,
                    loop_count: 1,
                    volume: 0.8,
                    state: 200,
                },
            );
            Ok(Some(Value::Ref(Some(id))))
        },
    );

    n.register(
        "javax/microedition/media/Manager",
        "createPlayer",
        "(Ljava/lang/String;)Ljavax/microedition/media/Player;",
        |vm, args| {
            let locator = args[0]
                .as_ref()?
                .and_then(|id| vm.heap.get_string(id).ok())
                .unwrap_or("")
                .to_string();
            let raw = vm.get_resource(&locator).map(|b| b.to_vec()).unwrap_or_default();
            let format = detect_audio_format(&raw);
            let pid = vm
                .host_data_mut::<MidpState>()
                .map(|s| s.audio.alloc_player_id())
                .unwrap_or(1);
            let id = vm.heap.alloc_native(
                "javax/microedition/media/Player",
                PlayerPayload {
                    id: pid,
                    format,
                    loop_count: 1,
                    volume: 0.8,
                    state: 200,
                },
            );
            Ok(Some(Value::Ref(Some(id))))
        },
    );

    n.register(
        "javax/microedition/media/Manager",
        "playTone",
        "(III)V",
        |vm, args| {
            let (note, dur, vol) = (args[0].as_int()?, args[1].as_int()?, args[2].as_int()?);
            if let Some(s) = vm.host_data::<MidpState>() {
                s.audio.play_tone(note, dur, vol);
            }
            Ok(None)
        },
    );

    n.register("javax/microedition/media/Player", "realize", "()V", |vm, args| {
        if let Some(p) = vm.heap.get_native_mut::<PlayerPayload>(args[0].as_non_null_ref()?) {
            if p.state < 200 {
                p.state = 200;
            }
        }
        Ok(None)
    });
    n.register("javax/microedition/media/Player", "prefetch", "()V", |vm, args| {
        if let Some(p) = vm.heap.get_native_mut::<PlayerPayload>(args[0].as_non_null_ref()?) {
            if p.state < 300 {
                p.state = 300;
            }
        }
        Ok(None)
    });
    n.register("javax/microedition/media/Player", "start", "()V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let info = vm
            .heap
            .get_native_mut::<PlayerPayload>(this)
            .map(|p| {
                p.state = 400;
                (p.id, p.format.clone(), p.loop_count, p.volume)
            });
        if let (Some((pid, fmt, loops, vol)), Some(s)) = (info, vm.host_data::<MidpState>()) {
            s.audio.play(pid, fmt, loops, vol);
        }
        Ok(None)
    });
    n.register("javax/microedition/media/Player", "stop", "()V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let pid = vm.heap.get_native_mut::<PlayerPayload>(this).map(|p| {
            p.state = 300;
            p.id
        });
        if let (Some(pid), Some(s)) = (pid, vm.host_data::<MidpState>()) {
            s.audio.stop(pid);
        }
        Ok(None)
    });
    n.register("javax/microedition/media/Player", "close", "()V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let pid = vm.heap.get_native_mut::<PlayerPayload>(this).map(|p| {
            p.state = 0;
            p.id
        });
        if let (Some(pid), Some(s)) = (pid, vm.host_data::<MidpState>()) {
            s.audio.stop(pid);
        }
        Ok(None)
    });
    n.register("javax/microedition/media/Player", "deallocate", "()V", |_vm, _| Ok(None));
    n.register("javax/microedition/media/Player", "setLoopCount", "(I)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let count = args[1].as_int()?;
        if let Some(p) = vm.heap.get_native_mut::<PlayerPayload>(this) {
            p.loop_count = count;
        }
        Ok(None)
    });
    n.register("javax/microedition/media/Player", "getState", "()I", |vm, args| {
        let state = vm
            .heap
            .get_native::<PlayerPayload>(args[0].as_non_null_ref()?)
            .map(|p| p.state)
            .unwrap_or(200);
        Ok(Some(Value::Int(state)))
    });
    n.register(
        "javax/microedition/media/Player",
        "getControl",
        "(Ljava/lang/String;)Ljavax/microedition/media/Control;",
        |vm, args| {
            let player_id = args[0].as_non_null_ref()?;
            let ctrl = vm
                .heap
                .alloc_instance("javax/microedition/media/control/VolumeControl");
            vm.heap
                .get_instance_mut(ctrl)?
                .fields
                .insert("player".into(), Value::Ref(Some(player_id)));
            Ok(Some(Value::Ref(Some(ctrl))))
        },
    );
    n.register(
        "javax/microedition/media/control/VolumeControl",
        "setLevel",
        "(I)I",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let level = args[1].as_int()?.clamp(0, 100);
            let player_obj = vm
                .heap
                .get_instance(this)?
                .fields
                .get("player")
                .and_then(|v| v.as_ref().ok().flatten());
            if let Some(p_obj) = player_obj {
                let vol = (level as f32) / 100.0;
                let pid = vm.heap.get_native_mut::<PlayerPayload>(p_obj).map(|p| {
                    p.volume = vol;
                    p.id
                });
                if let (Some(pid), Some(s)) = (pid, vm.host_data::<MidpState>()) {
                    s.audio.set_volume(pid, vol);
                }
            }
            Ok(Some(Value::Int(level)))
        },
    );
}

pub fn detect_audio_format(raw: &[u8]) -> AudioFormat {
    if raw.starts_with(b"RIFF") {
        AudioFormat::Wav(raw.to_vec())
    } else if raw.starts_with(b"MThd") {
        AudioFormat::Midi(parse_smf_midi(raw))
    } else {
        AudioFormat::Unknown
    }
}

/// Minimal Standard MIDI File (SMF) parser producing timed note-on/note-off events.
fn parse_smf_midi(data: &[u8]) -> Vec<MidiEvent> {
    if data.len() < 14 || &data[0..4] != b"MThd" {
        return Vec::new();
    }
    let header_len = u32::from_be_bytes([data[4], data[5], data[6], data[7]]) as usize;
    let division = u16::from_be_bytes([data[12], data[13]]);
    let tpqn = if (division & 0x8000) == 0 {
        (division & 0x7FFF).max(1) as f32
    } else {
        120.0
    };
    let mut tempo_us: f32 = 500_000.0; // default 120 BPM
    let mut events = Vec::new();

    let mut pos = 8 + header_len;
    while pos + 8 <= data.len() {
        if &data[pos..pos + 4] != b"MTrk" {
            break;
        }
        let trk_len = u32::from_be_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]]) as usize;
        pos += 8;
        let trk_end = (pos + trk_len).min(data.len());
        let mut p = pos;
        let mut time_sec = 0.0f32;
        let mut running_status: u8 = 0;

        while p < trk_end {
            let delta = read_vlq(data, &mut p, trk_end);
            time_sec += (delta as f32) * (tempo_us / 1_000_000.0) / tpqn;
            if p >= trk_end {
                break;
            }
            let mut status = data[p];
            if status < 0x80 {
                status = running_status;
            } else {
                p += 1;
                if status < 0xF0 {
                    running_status = status;
                }
            }

            if status == 0xFF {
                if p >= trk_end {
                    break;
                }
                let meta_type = data[p];
                p += 1;
                let len = read_vlq(data, &mut p, trk_end) as usize;
                if meta_type == 0x51 && len == 3 && p + 3 <= trk_end {
                    tempo_us = (((data[p] as u32) << 16) | ((data[p + 1] as u32) << 8) | (data[p + 2] as u32)) as f32;
                }
                p = (p + len).min(trk_end);
            } else if status == 0xF0 || status == 0xF7 {
                let len = read_vlq(data, &mut p, trk_end) as usize;
                p = (p + len).min(trk_end);
            } else {
                let kind = status & 0xF0;
                let channel = status & 0x0F;
                match kind {
                    0x80 | 0x90 => {
                        if p + 2 > trk_end {
                            break;
                        }
                        let note = data[p];
                        let vel = data[p + 1];
                        p += 2;
                        if channel != 9 {
                            // skip percussion channel 10 for melodic synth
                            events.push(MidiEvent {
                                time_sec,
                                note,
                                velocity: vel,
                                on: kind == 0x90 && vel > 0,
                            });
                        }
                    }
                    0xA0 | 0xB0 | 0xE0 => {
                        p = (p + 2).min(trk_end);
                    }
                    0xC0 | 0xD0 => {
                        p = (p + 1).min(trk_end);
                    }
                    _ => break,
                }
            }
        }
        pos = trk_end;
    }

    events.sort_by(|a, b| a.time_sec.partial_cmp(&b.time_sec).unwrap_or(std::cmp::Ordering::Equal));
    events
}

fn read_vlq(data: &[u8], pos: &mut usize, end: usize) -> u32 {
    let mut val = 0u32;
    for _ in 0..4 {
        if *pos >= end {
            break;
        }
        let b = data[*pos];
        *pos += 1;
        val = (val << 7) | ((b & 0x7F) as u32);
        if (b & 0x80) == 0 {
            break;
        }
    }
    val
}

struct Voice {
    note: u8,
    phase: f32,
    phase_inc: f32,
    amp: f32,
}

/// Lightweight polyphonic synthesizer `rodio::Source` for J2ME MIDI playback.
struct MidiSynthSource {
    events: Vec<MidiEvent>,
    event_idx: usize,
    sample_idx: u64,
    sample_rate: u32,
    voices: Vec<Voice>,
    loop_forever: bool,
    total_samples: u64,
}

impl MidiSynthSource {
    fn new(events: Vec<MidiEvent>, loop_forever: bool) -> Self {
        let sample_rate = 44_100;
        let last_t = events.last().map(|e| e.time_sec).unwrap_or(0.0);
        let total_samples = ((last_t + 0.3) * sample_rate as f32) as u64;
        Self {
            events,
            event_idx: 0,
            sample_idx: 0,
            sample_rate,
            voices: Vec::new(),
            loop_forever,
            total_samples,
        }
    }
}

impl Iterator for MidiSynthSource {
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        if self.sample_idx >= self.total_samples {
            if self.loop_forever && !self.events.is_empty() {
                self.sample_idx = 0;
                self.event_idx = 0;
                self.voices.clear();
            } else {
                return None;
            }
        }

        let t = self.sample_idx as f32 / self.sample_rate as f32;
        while self.event_idx < self.events.len() && self.events[self.event_idx].time_sec <= t {
            let ev = &self.events[self.event_idx];
            if ev.on {
                self.voices.retain(|v| v.note != ev.note);
                if self.voices.len() < 12 {
                    let freq = 440.0 * 2.0f32.powf((ev.note as f32 - 69.0) / 12.0);
                    self.voices.push(Voice {
                        note: ev.note,
                        phase: 0.0,
                        phase_inc: freq / self.sample_rate as f32,
                        amp: (ev.velocity as f32 / 127.0) * 0.14,
                    });
                }
            } else {
                self.voices.retain(|v| v.note != ev.note);
            }
            self.event_idx += 1;
        }

        let mut mix = 0.0f32;
        for v in &mut self.voices {
            // Soft triangle + sine blend for pleasant retro mobile sound
            let tri = 1.0 - 4.0 * (v.phase - 0.5).abs();
            mix += tri * v.amp;
            v.phase = (v.phase + v.phase_inc).fract();
        }
        self.sample_idx += 1;
        Some(mix.clamp(-0.8, 0.8))
    }
}

impl Source for MidiSynthSource {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        1
    }
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    fn total_duration(&self) -> Option<Duration> {
        if self.loop_forever {
            None
        } else {
            Some(Duration::from_secs_f32(
                self.total_samples as f32 / self.sample_rate as f32,
            ))
        }
    }
}
