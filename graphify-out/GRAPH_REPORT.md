# Graph Report - StreamFast  (2026-12-28)

## Corpus Check
- 18 files · ~21,811 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 2 file(s) not represented in the graph (top: (none) 2)

## Summary
- 556 nodes · 1176 edges · 22 communities (19 shown, 3 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 34 edges (avg confidence: 0.82)
- Token cost: 0 input · 0 output

## Community Hubs (Navigation)
- ui.rs
- windows.rs
- linux.rs
- aiostreams.rs
- mock_server.rs
- macos.rs
- fixtures.rs
- SfAvfPlayer
- challenger_regression_test.rs
- WindowsPlayer
- build_idr_pcm_nalu
- resolver_create_object_from_url
- MediaEngineNotify
- ui.rs
- streamfast
- AioStreamsClient
- types.rs
- DynamicRange
- AudioCodec
- D3D11CreateDevice
- VideoCodec

## God Nodes (most connected - your core abstractions)
1. `GstApi` - 38 edges
2. `StreamFastApp` - 35 edges
3. `generate_playable_h264_mp4()` - 28 edges
4. `generate_codec_probe_mp4()` - 26 edges
5. `WindowsPlayer` - 23 edges
6. `LinuxPlayer` - 19 edges
7. `MediaPlayer` - 19 edges
8. `AioStreamsClient` - 18 edges
9. `SfAvfPlayer` - 18 edges
10. `DynamicRange` - 18 edges

## Surprising Connections (you probably didn't know these)
- `probe_player_seek_nan_and_inf()` --calls--> `generate_playable_h264_mp4()`  [INFERRED]
  tests/challenger_regression_test.rs → src/fixtures.rs
- `profiles_404_falls_back_to_user_and_manifest()` --calls--> `encode_png_rgba()`  [INFERRED]
  tests/aiostreams_mock_test.rs → src/fixtures.rs
- `macos_inspect_media_hdr_dv_da_fixtures()` --calls--> `generate_codec_probe_mp4()`  [INFERRED]
  tests/player_macos_test.rs → src/fixtures.rs
- `macos_playback_frames_seek_pause_stop()` --calls--> `generate_playable_h264_mp4()`  [INFERRED]
  tests/player_macos_test.rs → src/fixtures.rs
- `acceptance_e2e_aiostreams_fetch_and_http_inspect()` --calls--> `create_player()`  [INFERRED]
  tests/acceptance_e2e_test.rs → src/player/mod.rs

## Import Cycles
- None detected.

## Communities (22 total, 3 thin omitted)

### Community 0 - "ui.rs"
Cohesion: 0.15
Nodes (7): AppMode, MockDemo, Normal, SmokeTest, SmokeState, StreamFastApp, texture_from_rgba()

### Community 1 - "windows.rs"
Cohesion: 0.03
Nodes (4): D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, DXGI_FORMAT_B8G8R8A8_UNORM, MF_MEDIA_ENGINE_EVENT_CANPLAY

### Community 2 - "linux.rs"
Cohesion: 0.05
Nodes (53): dlclose(), dlopen(), dlsym(), FnGErrorFree, FnGFree, FnGObjectSetBool, FnGObjectSetPtr, FnGSignalEmitGetPad (+45 more)

### Community 3 - "aiostreams.rs"
Cohesion: 0.16
Nodes (15): ApiEnvelope, CatalogMetaDto, CatalogResponseDto, extract_size_label(), is_numeric_size(), map_profile_dtos(), normalize_base_url(), parse_profiles_json() (+7 more)

### Community 4 - "mock_server.rs"
Cohesion: 0.10
Nodes (17): base64_encode(), catalog_json(), handle_connection(), hex_val(), is_valid_basic_auth(), is_valid_credentials(), MediaFixtures, MockAioStreamsServer (+9 more)

### Community 5 - "macos.rs"
Cohesion: 0.09
Nodes (25): cstr_to_string(), MacOsPlayer, map_dynamic_range(), map_track_info(), opt_codec(), sf_avf_create(), sf_avf_destroy(), sf_avf_free_buffer() (+17 more)

### Community 6 - "fixtures.rs"
Cohesion: 0.15
Nodes (35): build_audio_sample_entry(), build_colr_nclx(), build_dinf(), build_dvvc(), build_esds_aac_lc(), build_ftyp(), build_hdlr(), build_hvcc_main10() (+27 more)

### Community 7 - "SfAvfPlayer"
Cohesion: 0.08
Nodes (9): SfAvfPlayer, -clearReader, -currentReaderPosition, -dealloc, -downloadHttpAsseterror, -drivePlaybackIfReady, -openUrlOrPatherrorerrorLen, -setupReaderAtTimeerror (+1 more)

### Community 8 - "challenger_regression_test.rs"
Cohesion: 0.06
Nodes (21): adler32(), encode_png_rgba(), generate_asset_png(), create_player(), PlaybackState, Ended, Error, Idle (+13 more)

### Community 9 - "WindowsPlayer"
Cohesion: 0.13
Nodes (4): d3d11_create_texture_2d(), D3D11Texture2DDesc, DxgiSampleDesc, WindowsPlayer

### Community 10 - "build_idr_pcm_nalu"
Cohesion: 0.49
Nodes (4): BitWriter, build_idr_pcm_nalu(), build_pps_nalu(), build_sps_nalu()

### Community 11 - "resolver_create_object_from_url"
Cohesion: 0.20
Nodes (5): guid_to_codec_name(), has_mft(), probe_capabilities(), resolver_create_object_from_url(), to_media_url()

### Community 12 - "MediaEngineNotify"
Cohesion: 0.36
Nodes (3): MediaEngineNotify, .VTABLE, NotifyState

### Community 13 - "ui.rs"
Cohesion: 0.15
Nodes (5): badge(), dynamic_range_label(), format_state(), format_time(), render_capabilities_strip()

### Community 16 - "AioStreamsClient"
Cohesion: 0.28
Nodes (5): AioStreamsClient, HttpError, Other, Status, percent_encode()

### Community 17 - "types.rs"
Cohesion: 0.21
Nodes (10): CatalogItem, CatalogRef, ImageRgba, Manifest, WorkerMsg, CatalogLoaded, ManifestLoaded, PosterLoaded (+2 more)

### Community 18 - "DynamicRange"
Cohesion: 0.22
Nodes (9): contains_token(), parse_stream_metadata(), DynamicRange, DolbyVision, Hdr10, Hdr10Plus, Hlg, Sdr (+1 more)

### Community 19 - "AudioCodec"
Cohesion: 0.20
Nodes (10): AudioCodec, Aac, Ac3, Dts, Eac3, Flac, Opus, TrueHd (+2 more)

### Community 21 - "VideoCodec"
Cohesion: 0.29
Nodes (7): VideoCodec, Av1, H264, Hevc, Unknown, Vp9, video_codec_label()

## Knowledge Gaps
- **39 isolated node(s):** `streamfast`, `-currentReaderPosition`, `Normal`, `MockDemo`, `SmokeTest` (+34 more)
  These have ≤1 connection - possible missing edges. (Counts symbols only; 190 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **3 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `DynamicRange` connect `DynamicRange` to `windows.rs`, `linux.rs`, `aiostreams.rs`, `macos.rs`, `challenger_regression_test.rs`, `ui.rs`, `types.rs`?**
  _High betweenness centrality (0.165) - this node is a cross-community bridge._
- **Are the 3 inferred relationships involving `generate_playable_h264_mp4()` (e.g. with `.generate()` and `probe_player_seek_nan_and_inf()`) actually correct?**
  _`generate_playable_h264_mp4()` has 3 INFERRED edges - model-reasoned connections that need verification._
- **What connects `streamfast`, `-currentReaderPosition`, `Normal` to the rest of the system?**
  _39 weakly-connected nodes found - possible missing edges._
- **Should `ui.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.1497326203208556 - nodes in this community are weakly interconnected._
- **Why does `MediaPlayer` connect `macos.rs` to `ui.rs`, `windows.rs`, `linux.rs`, `challenger_regression_test.rs`, `WindowsPlayer`, `ui.rs`?**
  _High betweenness centrality (0.112) - this node is a cross-community bridge._
- **Are the 7 inferred relationships involving `generate_codec_probe_mp4()` (e.g. with `build_stco()` and `build_stsc()`) actually correct?**
  _`generate_codec_probe_mp4()` has 7 INFERRED edges - model-reasoned connections that need verification._
- **Should `windows.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.02666666666666667 - nodes in this community are weakly interconnected._