"""Deliberate-bug cases for group `en`: enlarging a picture in tiles, and its model on first use.

Loaded by mutation_check.py. Each case breaks one rule and names the test that should notice.
No model is needed: the tests use a scripted network, and scripted localhost transfers.
Format: (name, file, old, new, package, test target, test filter).
"""
MAIN = 'crates/local/ai-engine-rten/src/enlarge.rs'
CLEAR = 'crates/local/ai-engine-rten/src/enlarge/clear.rs'
TILES = 'crates/local/ai-engine-rten/src/enlarge/tiles.rs'
READY = 'crates/app/ai-client/src/folders/ready.rs'
FOLDERS = 'crates/app/ai-client/src/folders.rs'
R = 'craft-ai-engine-rten'
CL = 'craft-ai-client'
T = 'ready_native'

EN = [
    ('enlarge-size-unchecked', MAIN, '        check_size(width, height)?;\n        if !(1..=4)', '        if !(1..=4)', R, 'lib', 'refused_before_anything_is_allocated'),
    ('enlarge-pixel-count-unchecked', MAIN, '|| samples.len() != width * height * channels', '|| false', R, 'lib', 'refused_before_anything_is_allocated'),
    ('enlarge-cancel-ignored', MAIN, '        if self.cancel.load(Ordering::Relaxed) {', '        if false {', R, 'lib', 'cancel_stops_between_tiles'),
    ('enlarge-progress-stands-still', MAIN, '        self.step.done += 1;\n', '', R, 'lib', 'progress_counts_every_tile'),
    ('enlarge-answer-size-unchecked', MAIN, 'if values.len() != 3 * width * height {', 'if false {', R, 'lib', 'an_answer_of_the_wrong_size'),
    ('enlarge-crash-ends-the-worker', MAIN, 'guarded(|| self.network.run(w, h, planes))?', 'self.network.run(w, h, planes)?', R, 'lib', 'a_crash_in_the_model'),
    ('enlarge-tiles-without-overlap', TILES, 'let margin = (self.margin * GRID / 2).min((side - GRID) / 2);', 'let margin = 0;', R, 'lib', 'tiles_give_the_whole_picture'),
    ('enlarge-tiles-off-the-grid', TILES, 'let start = from.saturating_sub(margin);', 'let start = from.saturating_sub(margin + 1);', R, 'lib', 'the_kept_parts_cover'),
    ('enlarge-mirror-repeats-the-edge', TILES, 'if m < n { m } else { period - m }', 'if m < n { m } else { period - m - 1 }', R, 'lib', 'mirroring_stays_inside'),
    ('enlarge-colors-under-clear-pixels-used', CLEAR, '    let Some(alpha) = alpha else {\n        return out;\n    };', '    let Some(alpha) = alpha.filter(|_| false) else {\n        return out;\n    };', R, 'lib', 'colors_under_clear_pixels'),
    ('enlarge-sixteen-bits-cut-to-eight', MAIN, '*v = (value * 65535.0).round() as u16;', '*v = (value * 255.0).round() as u16 * 257;', R, 'lib', 'every_layout_comes_back'),
    ('enlarge-alpha-dropped', MAIN, 'out.samples.set(i, v.clamp(low, high));', 'let _ = (i, v, low, high);', R, 'lib', 'every_layout_comes_back'),
    ('model-damaged-file-kept', READY, 'if has_size(&path, file) && !matches(&path, file, cancel)? {', 'if false && has_size(&path, file) && !matches(&path, file, cancel)? {', CL, T, 'a_damaged_file_is_downloaded_again'),
    ('model-file-used-unchecked', READY, '    match verify_directory(route, directory, cancel, progress) {', '    match Ok::<_, AiError>(directory.join(&route.models[0].filename)).inspect(|_| {\n        let _ = (verify_directory, cancel, &progress);\n    }) {', CL, T, 'a_damaged_file_is_downloaded_again'),
    ('model-linked-copy-ignored', READY, 'if chosen.as_ref() != Some(&directory)', 'if false && chosen.as_ref() != Some(&directory)', CL, T, 'a_copy_in_a_linked_folder'),
    ('model-only-one-copy-tried', READY, 'self.candidates(route)?.into_keys()', 'self.candidates(route)?.into_keys().rev().take(1)', CL, T, 'a_copy_in_a_linked_folder'),
    ('model-unreadable-file-deleted', READY, 'Err(e) if e.kind == ErrorKind::Provider => Ok(false),', 'Err(e) if e.kind != ErrorKind::Cancelled => Ok(false),', CL, T, 'a_file_that_cannot_be_read'),
    ('model-downloaded-by-every-caller', READY, '        match lock.try_lock() {', '        match Ok::<(), TryLockError>(()) {', CL, T, 'callers_at_once_share_one_download'),
    ('model-wait-cannot-be-cancelled', READY, '        if cancel.load(Ordering::Relaxed) {\n            return Err(AiError::cancelled());\n        }\n        match lock', '        if cancel.load(Ordering::Relaxed) && false {\n            return Err(AiError::cancelled());\n        }\n        match lock', CL, T, 'a_waiting_caller'),
    ('model-wait-shows-nothing', READY, '                waiting();\n', '', CL, T, 'a_waiting_caller'),
    ('gone-download-folder-made-again', READY, 'std::fs::create_dir(destination)', 'std::fs::create_dir_all(destination)', CL, T, 'a_download_folder_that_has_gone'),
    ('download-folder-race-is-an-error', FOLDERS, 'Err(error) => self.chosen_default()?.ok_or(error),', 'Err(error) => Err(error),', CL, T, 'made_by_two_apps_at_once'),
]

# These two would wait for ever with the rule broken; the wait is cut short here.
EN_TIMEOUTS = {'model-wait-cannot-be-cancelled': 90, 'model-wait-shows-nothing': 90}
