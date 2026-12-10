"""Deliberate-bug cases for group `mg`: the MCP bridge's gateway to the Craft apps.

Loaded by mutation_check.py. Each case breaks one rule and names the test that should notice.
Format: (name, file, old, new, package, test target, test filter).
"""
A = 'crates/app/ai-mcp/src/apps/'
P = 'craft-ai-mcp'
L = 'crates/app/ai-agents/src/lib.rs'
Q = 'craft-ai-agents'

MG = [
    ('relative-command-started', L, 'if !raw.command.is_absolute() {', 'if false {', Q, 'lib', 'bad_rows_are_left_out'),
    ('any-app-id-accepted', L, 'if !valid_id(&raw.id) {', 'if false {', Q, 'lib', 'bad_rows_are_left_out'),
    ('app-list-not-capped', L, 'if apps.len() >= MAX_APPS {', 'if false {', Q, 'lib', 'the_list_is_capped'),
    ('app-line-not-capped', A + 'child.rs', 'if line.len().saturating_add(chunk.len()) > cap {', 'if false {', P, 'lib', 'capped_line_reader'),
    ('timed-out-connection-kept', A + 'child.rs', 'timeout.as_secs()\n                    );\n                    self.closed = Some(why.clone());', 'timeout.as_secs()\n                    );', P, 'lib', 'a_silent_app_times_out'),
    ('dead-connection-reused', A + 'mod.rs', 'if conn.as_ref().is_none_or(|c| c.closed().is_some()) {', 'if conn.is_none() {', P, 'lib', 'a_dead_connection_is_replaced'),
    ('unknown-tool-forwarded', A + 'mod.rs', '.any(|t| t.get("name").and_then(Value::as_str) == Some(tool))\n            {', '.any(|_| true)\n            {', P, 'lib', 'bad_arguments_are_tool_errors'),
    ('stdio-line-not-capped', 'crates/app/ai-mcp/src/stdio.rs', r"if line.last() != Some(&b'\n') && n > MAX_LINE {", 'if false {', P, 'lib', 'an_overlong_line_is_refused'),
    ('partial-tool-list-accepted', A + 'child.rs', '        // A partial list would be cached as complete, and calls to the rest refused.\n        Err(', '        return Ok(tools);\n        #[allow(unreachable_code)]\n        Err(', P, 'lib', 'a_tool_list_that_never_ends'),
    ('changed-tools-kept', A + 'mod.rs', 'let changed = conn.as_mut().is_some_and(Conn::take_tools_changed);', 'let changed = conn.as_mut().is_some_and(Conn::take_tools_changed) && false;', P, 'lib', 'read_again_after_the_app_says'),
    ('failed-write-not-reported', A + 'child.rs', '                    let _ = write_failed\n                        .send(Incoming::Closed(format!("writing to the app failed: {e}")));\n', '                    let _ = &write_failed;\n', P, 'lib', 'a_failed_write_ends_the_waiting_request'),
    ('stopped-app-keeps-cached-tools', A + 'mod.rs', 'if changed || conn.as_ref().is_some_and(|c| c.closed().is_some()) {', 'if changed {', P, 'lib', 'an_app_that_stopped_has_its_tools_read_again'),
    ('switch-not-asked', A + 'mod.rs', '        if (self.switch)() {', '        if true {', P, 'lib', 'the_launchers_switch_is_asked'),
    ('broken-list-switches-on', L, 'matches!(load(dir), Ok(Some(_)))', 'dir.join(APPS_FILE).is_file()', Q, 'lib', 'a_list_that_cant_be_read_turns_agents_off'),
    ('any-app-allowed', L, 'apps.iter().any(|a| a.id == app_id)', '!apps.is_empty()', Q, 'lib', 'allowed_only_while_the_list_names_it'),
    ('queued-call-runs-after-switch-off', A + 'mod.rs', '        let attempt = |conn: &mut Option<Conn>| {\n            if !(self.switch)() {', '        let attempt = |conn: &mut Option<Conn>| {\n            if false {', P, 'lib', 'a_refused_call_does_not_start_the_app'),
    ('list-waits-on-a-call', A + 'mod.rs', 'let running = self.hold(s, false, |c| {', 'let running = self.hold(s, true, |c| {', P, 'lib', 'a_long_call_does_not_hold_up'),
    ('held-app-not-stopped', A + 'mod.rs', '        while slot.stop.load(Ordering::SeqCst)\n', '        while false\n', P, 'lib', 'an_app_held_for_a_moment_is_stopped'),
    ('restarted-app-list-not-kept', A + 'mod.rs', '                    *lock(&slot.tools) = Some(Arc::clone(&list));\n                    list', '                    list', P, 'lib', 'a_call_that_restarts_its_app_does_not_hold_up'),
    ('invalid-id-dispatched', 'crates/app/ai-mcp/src/mcp.rs', '|| id.as_ref().is_some_and(|v| !valid_id(v))', '|| false', P, 'lib', 'malformed_envelopes_are_invalid_requests'),
    # #208: an app taken off the list after the gateway started.
    ('removed-app-still-offered', A + 'mod.rs', '        self.offered(i)?;\n        Ok(i)', '        Ok(i)', P, 'lib', 'an_app_taken_off_the_list_is_no_longer_offered'),
    ('removed-app-still-listed', A + 'mod.rs', '            .enumerate()\n            .filter(|(i, _)| self.still_offered(*i))\n            .map(|(_, (a, s))| {', '            .enumerate()\n            .map(|(_, (a, s))| {', P, 'lib', 'an_app_taken_off_the_list_is_no_longer_offered'),
    ('removed-app-still-searched', A + 'mod.rs', 'None => self.offered_apps().map(|(i, _)| i).collect(),', 'None => (0..self.apps.len()).collect(),', P, 'lib', 'an_app_taken_off_the_list_is_no_longer_offered'),
    ('removed-app-server-kept', A + 'mod.rs', '        slot.stop_soon();\n        false', '        false', P, 'lib', 'discovery_stops_the_server_of_an_app_taken_off_the_list'),
    ('removed-app-kept-after-holder', A + 'mod.rs', 'if !(self.switch)() || !(self.allow)(&slot.id) {', 'if !(self.switch)() {', P, 'lib', 'a_held_app_taken_off_the_list_is_stopped'),
    ('removed-app-kept-after-failed-list', A + 'mod.rs', '            let out = attempt(conn);\n', '            let out = attempt(conn);\n            if out.is_err() {\n                return out;\n            }\n', P, 'lib', 'an_app_whose_tool_list_fails_after_it_is_taken_off_the_list'),
    ('queued-call-runs-after-app-removed', A + 'mod.rs', '            if !(self.allow)(&app.id) {\n                slot.close(conn);', '            if false {\n                slot.close(conn);', P, 'lib', 'a_refused_call_does_not_start_the_app'),
    ('removed-app-kept-after-call', A + 'mod.rs', 'if !(self.switch)() || !(self.allow)(&app.id) {', 'if !(self.switch)() {', P, 'lib', 'a_running_call_finishes_then_its_app_is_stopped'),
    ('removed-during-start-still-called', A + 'mod.rs', '            if !(self.allow)(&app.id) {\n                return Err(not_offered(&app.name));\n            }\n            f(c, &list)', '            f(c, &list)', P, 'lib', 'an_app_taken_off_the_list_while_it_starts_is_not_called'),
]
