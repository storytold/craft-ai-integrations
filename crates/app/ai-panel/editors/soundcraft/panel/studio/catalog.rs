pub(super) const COMMANDS: &str = "audiosuite.process clips:cs process:s ?params:params
track.input tracks:ts input:s
automation.clear track:t param:s start:time end:time
automation.clip_gain_to_volume tracks:ts start:time end:time
automation.copy_to_send tracks:ts send:slot
automation.set_point track:t param:s at:time value:f
automation.thin tracks:ts tolerance:f
automation.volume_to_clip_gain tracks:ts start:time end:time
automation.write_range track:t param:s start:time end:time value:f
clip.auto_rename clips:cs name:s ?number:u ?zeros:u ?suffix:s
clip.bring_to_front clips:cs
clip.color clips:cs color:rgb
clip.edit_lock clips:cs
clip.effects_bypass clips:cs value:b
clip.effects_set clips:cs params:params
clip.elastic_properties clips:cs ratio:f
clip.gain clips:cs db:f
clip.group clips:cs
clip.identify_sync_point clip:c at:time
clip.loop clips:cs count:pos
clip.place_source source:u track:t at:time
clip.quantize_to_grid clips:cs
clip.rating clips:cs rating:u
clip.remove_sync_point clips:cs
clip.rename clip:c name:s
clip.send_to_back clips:cs
clip.time_lock clips:cs
clip.ungroup clips:cs
clip.unloop clips:cs mode:s
edit.duplicate tracks:ts start:time end:time
edit.fades_create clip:c side:s length:pos ?shape:s ?curvature:f
edit.fades_delete tracks:ts start:time end:time
edit.move_clips clips:cs to:time ?track:t
edit.mute_clips clips:cs
edit.separate tracks:ts at:time
edit.separate_on_grid tracks:ts start:time end:time
edit.trim_clip clip:c ?start:time ?end:time
event.add_key_change key:s ?at:time
event.change_duration clips:cs set:pos
event.change_velocity clips:cs set:vel
event.extract_chords tracks:ts start:time end:time
event.flatten_performance clips:cs
event.identify_beat start:time end:time bars:pos ?beats:u
event.meter numerator:pos denominator:pos ?at:time
event.quantize clips:cs ?grid:s ?strength:f ?swing:f
event.remove_duplicate_notes clips:cs
event.restore_performance clips:cs
event.tempo bpm:f ?at:time
event.tempo_constant bpm:f start:time end:time
event.tempo_linear start:time end:time ?start_bpm:f end_bpm:f ?resolution:s
event.tempo_parabolic start:time end:time ?start_bpm:f end_bpm:f ?curvature:f ?resolution:s
event.tempo_remove at:time
event.tempo_s_curve start:time end:time ?start_bpm:f end_bpm:f ?resolution:s
event.transpose clips:cs semitones:i
markers.add name:s at:time ?kind:s ?ruler:u
markers.delete id:u
markers.edit id:u ?name:s ?comments:s ?at:time ?color:rgb
midi.note_delete clip:c indices:ids
midi.note_edit clip:c index:u ?pitch:pitch ?start_ticks:u ?length_ticks:pos ?velocity:vel
midi.notes_move clip:c indices:ids ?ticks:i ?semitones:i
mix.automation_mode tracks:ts mode:s
mix.insert track:t slot:slot plugin:s ?params:params
mix.insert_bypass track:t slot:slot value:b
mix.insert_move track:t from:slot to:slot
mix.insert_param track:t slot:slot param:s value:f
mix.insert_params track:t slot:slot params:params
mix.insert_remove track:t slot:slot
mix.instrument track:t plugin:s ?params:params
mix.instrument_param track:t param:s value:f
mix.mute tracks:ts value:b
mix.new_bus name:s ?format:channel_format
mix.pan tracks:ts pan:f ?index:u
mix.phase_invert tracks:ts value:b
mix.send track:t slot:slot bus:s ?level_db:f ?pre_fader:b
mix.send_level track:t slot:slot ?db:f ?pan:f ?mute:b ?pre_fader:b
mix.send_remove track:t slot:slot
mix.send_surround_pan track:t slot:slot ?x:f ?y:f ?z:f ?divergence:f ?center:f ?lfe_db:f ?clear:b
mix.solo tracks:ts value:b ?exclusive:b
mix.solo_safe tracks:ts value:b
mix.surround_pan tracks:ts ?x:f ?y:f ?z:f ?divergence:f ?center:f ?lfe_db:f ?clear:b
mix.trim tracks:ts db:f
mix.volume tracks:ts db:f
track.bypass_inserts tracks:ts bypass:b
track.change_width tracks:ts format:channel_format
track.coalesce_trim tracks:ts
track.color tracks:ts color:rgb
track.comments track:t comments:s
track.convert_aux_to_folder tracks:ts
track.create_click
track.delete tracks:ts
track.designate_target_playlist tracks:ts index:u
track.duplicate tracks:ts ?playlists:b ?automation:b ?inserts:b ?sends:b
track.elastic tracks:ts algorithm:s
track.group tracks:ts name:s ?edit:b ?mix:b
track.group_modify group:u ?tracks:ts ?name:s ?edit:b ?mix:b
track.group_toggle group:u
track.make_inactive tracks:ts inactive:b
track.move track:t to:u
track.move_to_folder tracks:ts folder:t
track.move_to_new_folder tracks:ts name:s
track.mute_sends tracks:ts mute:b
track.new name:s kind:s ?format:channel_format ?instrument:s ?count:pos ?timebase:s
track.object tracks:ts object:b
track.output tracks:ts output:s
track.playlist_duplicate track:t name:s
track.playlist_new track:t name:s
track.playlist_promote track:t playlist:u start:time end:time
track.playlist_select track:t index:u
track.remove_from_folder tracks:ts
track.rename track:t name:s
track.show_target_playlist tracks:ts
track.timebase tracks:ts ticks:b
track.trim_automation_write tracks:ts start:time end:time db:f
track.ungroup group:u
track.vca tracks:ts vca:t";
