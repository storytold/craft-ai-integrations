use super::{Value, Voice, json};

/// Difference arrays keep dense sustained notes linear in notes plus the bounded bins.
pub(super) fn page(voices: &[Voice<'_>], offset: usize, limit: usize) -> (Vec<Value>, usize) {
    let mut rows = Vec::new();
    let mut total = 0;
    for voice in voices {
        if voice.span <= 0 {
            continue;
        }
        let width = (voice.span as u64).div_ceil(128).max(1);
        let count = (voice.span as u64).div_ceil(width).min(128) as usize;
        let mut occupancy = vec![0i64; count + 1];
        let mut pitch_changes = vec![[0i64; 128]; count + 1];
        let mut onsets = vec![0usize; count];
        for note in voice.notes.iter() {
            let start = (note.start.max(0) as u64 / width) as usize;
            let end = ((note.start.saturating_add(note.length).min(voice.span).max(0) as u64).div_ceil(width) as usize).min(count);
            if start >= end {
                continue;
            }
            occupancy[start] += 1;
            occupancy[end] -= 1;
            onsets[start] += usize::from(note.start >= 0);
            let pitch = usize::from(note.pitch.min(127));
            pitch_changes[start][pitch] += 1;
            pitch_changes[end][pitch] -= 1;
        }
        let mut active = 0i64;
        let mut pitches = [0i64; 128];
        for i in 0..count {
            active += occupancy[i];
            for (pitch, change) in pitches.iter_mut().zip(pitch_changes[i]) {
                *pitch += change;
            }
            if total >= offset && rows.len() < limit {
                rows.push(json!({"voice":voice.name,"start_tick":i as u64*width,"end_tick":((i+1) as u64*width).min(voice.span as u64),"notes":active,"onsets":onsets[i],
                    "pitches":pitches.iter().enumerate().filter_map(|(pitch,&n)|(n>0).then_some(pitch)).collect::<Vec<_>>()}));
            }
            total += 1;
        }
    }
    (rows, total)
}
