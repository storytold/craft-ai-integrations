"""Deliberate-bug cases for group `en`: enlarging a picture in tiles, and its model on first use.

Loaded by mutation_check.py. Each case breaks one rule and names the test that should notice.
No model is needed: the tests use a scripted network, and scripted localhost transfers.
Format: (name, file, old, new, package, test target, test filter).
"""
MAIN = 'crates/local/ai-engine-rten/src/enlarge.rs'
CLEAR = 'crates/local/ai-engine-rten/src/enlarge/clear.rs'
TILES = 'crates/local/ai-engine-rten/src/enlarge/tiles.rs'
READY = 'crates/app/ai-client/src/folders/ready.rs'
LOCK = 'crates/foundation/ai-models/src/lock.rs'
STORE = 'crates/foundation/ai-models/src/store.rs'
M = 'craft-ai-models'
R = 'craft-ai-engine-rten'
CL = 'craft-ai-client'
DOWNLOAD = 'crates/local/ai-comfy-env/src/download.rs'
WATCH = 'crates/local/ai-comfy-env/src/download/watch.rs'
E = 'craft-ai-comfy-env'
T = 'ready_native'

EN = [
    ('enlarge-size-unchecked', MAIN, '        check_size(width, height)?;\n        if !(1..=4)', '        if !(1..=4)', R, 'lib', 'refused_before_anything_is_allocated'),
    ('enlarge-pixel-count-unchecked', MAIN, '|| samples.len() != width * height * channels', '|| false', R, 'lib', 'refused_before_anything_is_allocated'),
    ('enlarge-cancel-ignored', MAIN, '        if self.cancel.load(Ordering::Relaxed) {', '        if false {', R, 'lib', 'cancel_stops_between_tiles'),
    ('enlarge-cancel-ignored-in-the-last-tile', MAIN, '        self.step.done += 1;\n        self.start()', '        self.step.done += 1;\n        self.start().or_else(|e| if self.step.done == self.step.total { Ok(()) } else { Err(e) })', R, 'lib', 'cancel_stops_between_tiles'),
    ('enlarge-threads-uncapped', MAIN, 'cores.clamp(1, MAX_THREADS)', 'cores.max(1)', R, 'lib', 'the_engine_runs_on_a_few_threads'),
    ('enlarge-own-threads-unused', MAIN, '.with_thread_pool(Some(Arc::new(pool)))', '.with_thread_pool(Some(Arc::new(pool)).filter(|_| false))', R, 'lib', 'the_engine_runs_on_a_few_threads'),
    ('enlarge-alpha-edge-beside-a-tile-missed', CLEAR, '    (y.keep.start.saturating_sub(1)..(y.keep.end + 1).min(h))', '    (y.keep.start..y.keep.end.min(h))', R, 'lib', 'an_alpha_edge_between_tiles'),
    ('enlarge-alpha-edge-beside-a-column-missed', CLEAR, '(x.keep.start.saturating_sub(1)..(x.keep.end + 1).min(w))', '(x.keep.start..x.keep.end.min(w))', R, 'lib', 'an_alpha_edge_between_tiles'),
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
    ('model-downloaded-by-every-caller', LOCK, '        match lock.try_lock() {', '        match Ok::<(), TryLockError>(()) {', CL, T, 'callers_at_once_share_one_download'),
    ('model-wait-cannot-be-cancelled', LOCK, '                std::thread::sleep(LOOK_AGAIN);\n                if cancel.load(Ordering::Relaxed) {', '                std::thread::sleep(LOOK_AGAIN);\n                if cancel.load(Ordering::Relaxed) && false {', CL, T, 'a_waiting_caller'),
    ('model-wait-shows-nothing', LOCK, '                waiting()?;\n', '', CL, T, 'a_waiting_caller'),
    ('gone-download-folder-made-again', READY, 'std::fs::create_dir(destination)', 'std::fs::create_dir_all(destination)', CL, T, 'a_download_folder_that_has_gone'),
    ('listed-suggested-folder-added-again', STORE, 'folders.iter_mut().find(|f| is_at(f, &place))', 'folders.iter_mut().find(|f| is_at(f, &place) && false)', CL, T, 'already_in_the_list'),
    ('another-linked-folder-promoted', STORE, 'folders.iter_mut().find(|f| is_at(f, &place))', 'folders.iter_mut().filter(|f| is_at(f, &place) || true).last()', CL, T, 'already_in_the_list'),
    ('enlarge-model-bytes-unchecked', MAIN, 'if !digest(&bytes).eq_ignore_ascii_case(sha256) {', 'if false && !digest(&bytes).eq_ignore_ascii_case(sha256) {', R, 'lib', 'a_file_that_is_not_a_model'),
    ('enlarge-clear-picture-tells-nothing', MAIN, '        pace.start()?;\n        if !visible {\n            return Ok(out);\n        }', '        if !visible {\n            return Ok(out);\n        }\n        pace.start()?;', R, 'lib', 'a_fully_clear_picture'),
    ('download-folder-chosen-meanwhile-ignored', STORE, 'Some(folder) = folders.iter().find(|f| is_download_folder(f))', 'Some(folder) = folders.iter().find(|f| is_download_folder(f) && false)', M, 'lib', 'a_default_chosen_meanwhile'),
    # SKIPPED where the file system ignores letter case (macOS, Windows): the test says so.
    ('model-copy-in-other-letters-ignored', READY, 'name.eq_ignore_ascii_case(&file.filename)', 'name == file.filename', CL, T, 'named_in_other_letters'),
    ('download-stall-never-ends', DOWNLOAD, '.timeout_per_read(Some(config.stall_timeout))', '.timeout_per_read(None)', E, 'download', 'into_memory_that_stops_moving'),
    ('download-stall-called-an-interruption', DOWNLOAD, 'matches!(ureq::Error::from(error), ureq::Error::Timeout(_))', 'matches!(ureq::Error::from(error), ureq::Error::StatusCode(_))', E, 'download', 'a_download_that_stops_moving'),
    ('download-without-data-never-ends', WATCH, 'since.is_some_and(|since| since.elapsed() > limit)', 'since.is_some_and(|since| since.elapsed() > limit && false)', E, 'download', 'everything_but_the_file'),
    ('download-without-data-called-an-interruption', WATCH, 'self.stalled.store(stalled, Ordering::Relaxed);', '', E, 'download', 'everything_but_the_file'),
    ('download-cancel-waits-for-the-source', WATCH, 'stalled || self.canceled()', 'stalled', E, 'download', 'cancel_ends_a_read'),
    ('download-waits-for-ever-for-an-answer', DOWNLOAD, '                .timeout_recv_response(Some(config.stall_timeout))\n                .timeout_per_read(Some(config.stall_timeout))\n', '', E, 'download', 'never_answers'),
    ('download-slow-file-cut-off', DOWNLOAD, 'self.open(watch.agent(), &file.source.url(), from, token, None)?', 'self.open(watch.agent(), &file.source.url(), from, token, Some(self.config.body_timeout))?', E, 'download', 'keeps_moving'),
    ('download-cancel-in-a-stall-is-a-failure', DOWNLOAD, 'if cancel.load(Ordering::Relaxed) && !matches!(outcome, Ok(Attempt::Done)) {', 'if false {', E, 'download', 'source_is_silent'),
    ('store-other-name-not-found', 'crates/foundation/ai-models/src/find.rs', '        for (path, _) in candidates {', '        for (path, _) in candidates.into_iter().filter(|(p, _)| has_name(p, wanted.filename)) {', M, 'it', 'named_differently'),
    ('store-changed-file-still-trusted', 'crates/foundation/ai-models/src/verified.rs', 'entry.version == version)', 'entry.version.size == version.size)', M, 'it', 'read_once_for_all_apps'),
    ('store-replaced-file-still-trusted', 'crates/foundation/ai-models/src/verified.rs', 'entry.version == version)', 'entry.version.size == version.size && entry.version.modified == version.modified)', M, 'it', 'in_the_place_of_a_checked_one'),
    # Caught on Windows only: on Unix the time of the last change of any kind tells the two apart too.
    ('store-close-change-not-seen', 'crates/foundation/ai-models/src/verified.rs', 'after.subsec_nanos()', 'after.subsec_micros() * 1000', M, 'it', 'read_once_for_all_apps'),
    ('store-set-unchecked', 'crates/foundation/ai-models/src/find.rs', '        if !is_model(verified, &folder.join(file.filename), file, check)? {', '        if !is_model(verified, &folder.join(file.filename), file, check)? && false {', M, 'it', 'several_files_must_be'),
    ('store-second-look-skipped', 'crates/foundation/ai-models/src/obtain.rs', '            if let Some(path) = find(check)? {\n                return Ok(Ok(path));', '            if let Some(path) = find(check)?.filter(|_| false) {\n                return Ok(Ok(path));', M, 'it', 'download_it_once'),
    ('store-unlisted-suite-folder-ignored', STORE, '.chain(self.suite.clone())', '.chain(self.suite.clone().filter(|_| false))', M, 'it', 'without_being_listed'),
    ('store-unfinished-download-found', 'crates/foundation/ai-models/src/find.rs', 'candidates.retain(|(path, _)| !is_unfinished(path));', '', M, 'it', 'not_in_place_yet'),
    # SKIPPED where the machine allows no directory links: the test says so.
    ('store-long-way-to-a-folder-first', 'crates/foundation/ai-models/src/walk.rs', 'folders.pop_front()', 'folders.pop_back()', M, 'it', 'shortest_way'),
    ('store-linked-file-not-shared', STORE, '(plain && path.starts_with(folder))', '(plain && path.starts_with(folder) && false)', M, 'it', 'shortest_way'),
    ('store-step-up-counts-as-shared', STORE, '(plain && path.starts_with(folder))', '((plain || true) && path.starts_with(folder))', M, 'it', 'shortest_way'),
    ('store-another-programs-folder-chosen', STORE, 'if is_another_programs(folders, &place) {', 'if is_another_programs(folders, &place) && false {', M, 'it', 'another_programs_folder'),
    ('store-another-programs-folder-shown', STORE, '!is_another_programs(&folders, &same_place_key(path))', '!is_another_programs(&folders, &same_place_key(path)) || true', M, 'it', 'another_programs_folder'),
    ('store-cancel-of-a-reading-goes-on', 'crates/foundation/ai-models/src/find.rs', '    go_on(check)?;\n    Ok(answer)', '    Ok(answer)', M, 'it', 'cancel_is_not_the_same'),
    ('store-download-not-read', 'crates/foundation/ai-models/src/obtain.rs', 'if !has_bytes(&mut verified, &destination.join(file.filename), file, check)? {', 'if false {', M, 'it', 'other_bytes_is_refused'),
    ('store-damaged-file-given-to-the-download', 'crates/foundation/ai-models/src/obtain.rs', 'if !self.has_room(&destination, wanted, check)? {', 'if false {', M, 'it', 'does_not_block_it'),
    ('store-other-version-overwritten', 'crates/foundation/ai-models/src/obtain.rs', 'if !self.has_room(&destination, wanted, check)? {', 'if false {', M, 'it', 'do_not_replace_each_other'),
    ('store-finished-part-of-a-set-counts-as-other', 'crates/foundation/ai-models/src/obtain.rs', 'if !right || !is_model(', 'if right || !is_model(', M, 'it', 'a_set_is_downloaded_once'),
    ('store-missing-folder-made-again', 'crates/foundation/ai-models/src/obtain.rs', 'if !root.is_dir() {', 'if false {', M, 'it', 'is_not_made_again'),
    ('store-model-not-locked', 'crates/foundation/ai-models/src/obtain.rs', 'let _model = self.model_locks(wanted, cancel)?;', '', M, 'it', 'name_the_folder_differently'),
    ('store-set-in-a-sub-folder-not-found', 'crates/foundation/ai-models/src/find.rs', 'path.ancestors().nth(up)', 'path.ancestors().nth(up.min(1))', M, 'it', 'a_set_is_downloaded_once'),
    ('store-cancel-waits-for-the-listing', 'crates/foundation/ai-models/src/walk.rs', '            go_on()?;\n', '            let _ = go_on();\n', M, 'lib', 'ends_the_listing_at_once'),
    ('refused-file-still-counts-as-checked', READY, 'self.models.forget(&directory.join(&file.filename));', 'let _ = file;', CL, T, 'counts_as_checked'),
    ('store-cancel-is-not-found', 'crates/foundation/ai-models/src/find.rs', 'Check::Hash { cancel, .. } if cancel.load(Ordering::Relaxed)', 'Check::Hash { cancel, .. } if cancel.load(Ordering::Relaxed) && false', M, 'it', 'cancel_is_not_the_same'),
    # SKIPPED where the machine allows no directory links: the test says so.
    ('store-link-changed-during-reading-trusted', 'crates/foundation/ai-models/src/verified.rs', 'resolved(path) != file || ', '', M, 'it', 'changed_during_the_reading'),
]

# These two would wait for ever with the rule broken; the wait is cut short here.
EN_TIMEOUTS = {'model-wait-cannot-be-cancelled': 90, 'model-wait-shows-nothing': 90}
