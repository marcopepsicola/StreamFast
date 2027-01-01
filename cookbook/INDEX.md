<!-- Cookbook index. One line per entry, appended by tools/cookbook_add.sh. Grep this file by tag or title; never read it whole; never read an entry you did not find here. -->
<!-- C<nnnn> | <title> | <tags> | <date> | <phase>/<task> | origin: <source section or report id> -->
C0001 | Simulate missing libmpv or ffmpeg for the player tests | test,libmpv,ffmpeg,windows | 2026-12-29 | 1.1/T2 | -
C0002 | Test a versions list still loading without network | test,ui,streams,async | 2026-12-29 | 1.2/T3 | -
C0003 | Position a scrolling list once and test the row is visible | test,ui,egui,scroll | 2026-12-29 | 1.2/T4 | -
C0004 | Test which address a UI action asks the server | test,ui,streams,http | 2026-12-29 | 1.3/T2 | -
C0005 | Test that client errors leak no address, uuid or password | test,http,errors,privacy | 2026-12-29 | 1.3/T3 | -
C0006 | Test the series sheet, its errors and retries without network | test,ui,series,errors | 2026-12-29 | 1.3/T4 | -
C0007 | Test the browse page, its catalogs and loading errors | test,ui,catalogs,errors | 2026-12-29 | 1.3/T5 | -
C0008 | Test a title action, its refusal and the notice over every window | test,ui,actions,errors,egui | 2026-12-29 | 1.3/T6 | -
C0009 | Test that the watch position survives closing the video or the app | test,ui,resume,seek,libmpv | 2026-12-29 | 1.4/T5 | -
C0010 | Test which catalogs the client keeps from a server list | test,http,catalogs,jellyfin,stremio,cache | 2026-12-29 | 2.1/T1 | -
C0011 | Measure simultaneous catalog requests, a slow and a failing catalog | test,http,catalogs,concurrency,errors | 2026-12-29 | 2.1/T2 | -
C0012 | Test which Home rows are asked while scrolling | test,ui,catalogs,scroll,egui | 2026-12-29 | 2.1/T3 | -
C0013 | Test which posters are asked, drawn and evicted while scrolling | test,ui,posters,scroll,memory,egui | 2026-12-29 | 2.1/T4 | -
C0014 | Keep a scrolled page still when something above it changes height | test,ui,egui,scroll,catalogs | 2026-12-29 | 2.1/T5 | -
C0015 | Test every address a search asks, and that a replaced search stops | test,ui,http,search,concurrency | 2026-12-29 | 2.1/T6 | -
C0016 | Test that a scrolling window draws nothing past its edges | test,ui,egui,scroll,clip | 2026-12-29 | 2.1/T7 | -
C0017 | Test a screen that covers the window from the click to the first video frame | test,ui,egui,libmpv,opengl | 2026-12-29 | 2.2/T1 | -
C0018 | Know when a libmpv seek has really arrived before trusting the position | libmpv,seek,resume,test | 2026-12-30 | 2.2/T2 | -
C0019 | Send background reports one at a time and in order, and prove it | test,http,threads,jellyfin,playback | 2026-12-30 | 2.2/T3 | -
C0020 | Recover a watch point after a crash when the server's list lags behind | test,resume,crash,jellyfin,profiles | 2026-12-30 | 2.2/T4 | -
C0021 | Test the updater without replacing the running exe | test,updater,sha256,http | 2026-12-30 | 2.2/T5 | -
C0022 | Check whether update() runs while the window is minimized | test,eframe,minimized,window,playback | 2026-12-30 | 2.2/T6 | -
C0023 | Measure when pictures reach the screen, with a fake Jellyfin server | test,images,timing,jellyfin,egui | 2026-12-30 | 2.3/T1 | -
C0024 | See what the app really draws when screen captures are white | ui,screenshot,egui,windows,verify | 2026-12-30 | 2.3/T1 | -
C0025 | Follow redirects by hand so a secret header stays on our server | http,redirect,ureq,token,privacy,images | 2026-12-30 | 2.3/T2 | -
C0026 | Read server lists so an odd field never loses the list | serde,json,jellyfin,stremio,errors | 2026-12-30 | 2.3/T3 | -
C0027 | Test the image queue: cap, order, abandoned downloads and memory | test,images,queue,concurrency,memory,scroll,jellyfin | 2026-12-30 | 2.3/T4 | -
C0028 | Look at every logo case of the banner and the sheet, and test that nothing moves | test,ui,logo,screenshot,layout,jellyfin,egui | 2026-12-30 | 2.3/T5 | -
C0029 | Tell which source a painted picture came from, and prove the poster is never drawn | test,ui,images,landscape,poster,jellyfin | 2026-12-30 | 2.3/T6 | -
C0030 | Keep a secret read from the server in memory only, and prove it does not leak | test,secrets,privacy,tmdb,jellyfin,logo | 2026-12-30 | 2.3/T7 | -
C0031 | Search a second source only for pictures the server cannot give, once per session | images,tmdb,queue,http,secrets,test | 2026-12-30 | 2.3/T8 | -
C0032 | Build a trial exe with libmpv inside and check commits for secrets before a release | release,build,libmpv,secrets,smoke-test,timing | 2026-12-30 | 2.3/T9 | -
C0033 | Rounded pictures in egui: bar in the corner, soft gradient, real font weights | ui,egui,fonts,gradient,progress,test | 2026-12-30 | 2.4/T1 | -
C0034 | Hand-painted egui components: text that wraps by a hair, late hint, contents past the frame | ui,egui,layout,text,scroll,test | 2026-12-30 | 2.4/T2 | -
C0035 | Look of egui pages by screenshot: hairline beside a fade, panel line, mouse states | ui,egui,screenshot,gradient,preview | 2026-12-30 | 2.4/T3 | -
C0036 | Keep a clickable box above an Order::Debug window, and read spinner pictures right | ui,egui,area,layers,notice,test,screenshot | 2026-12-30 | 2.4/T5 | -
C0037 | Home banner and rows: wrapped text at a margin, true picture-less cases in the demo, rounded pictures in tests | ui,egui,layout,text,test,images,screenshot | 2026-12-30 | 2.4/T6 | -
C0038 | Screenshots of hover, scroll and windows with injected input; tests of poster cards without painted names | ui,egui,screenshot,test,posters,scroll,layout | 2026-12-30 | 2.4/T7 | -
C0039 | Page a catalog to its real end and retry failures | http,catalogs,paging,retry,test | 2026-12-30 | 2.4/T10 | -
C0040 | Measure and fix slow pictures while scrolling | images,timing,scroll,egui,ureq,test | 2026-12-30 | 2.4/T10 | -
C0041 | Compare an app page with its approved preview by pixels; grainy pictures; a false title timing | ui,egui,screenshot,verify,images,timing | 2026-12-30 | 2.4/T8 | -
C0042 | Rebuild the approved pictures of the 2.4 Home from the preview | ui,egui,screenshot,preview,verify | 2026-12-30 | 2.4/T9 | -
C0043 | Album of every app screen: before and after pictures, new scenes, repeatable screenshots | ui,egui,screenshot,verify,test | 2026-12-30 | 2.5/T1 | -
C0044 | Play files with sound in the player tests without being heard | test,libmpv,audio | 2026-12-30 | 2.5/T13 | -
C0045 | Restyle egui check box, slider and drop-down: list height, side, keyboard, disabled | ui,egui,widgets,combobox,slider,test | 2026-12-30 | 2.5/T2 | -
C0046 | Clickable rows with buttons inside, right-click menu width, tags that wrap whole | ui,egui,widgets,menu,layout,click | 2026-12-30 | 2.5/T2 | -
C0047 | Full-window page over the current one: columns, Esc with drop-downs, test of a cut list | ui,egui,layout,scroll,combobox,test | 2026-12-30 | 2.5/T3 | -
C0048 | Round window with scrolling contents: picture under the corners, scroll bar, row hover | ui,egui,scroll,rounding,image,screenshot | 2026-12-31 | 2.5/T4 | -
C0049 | Fixed-size window with window_frame, and list rows whose height comes from their text | ui,egui,area,layout,scroll,widgets | 2026-12-31 | 2.5/T5 | -
C0050 | Scroll bar beside a grid in window_frame, and messages that never move the page | ui,egui,scroll,window,layout,messages | 2026-12-31 | 2.5/T6 | -
C0051 | Form that keeps its button on a short window, centred rows, menu with a growing list | ui,egui,layout,form,menu,scroll,test | 2026-12-31 | 2.5/T7 | -
C0052 | Controls over the video: test on the old code first, bar track, steady digits, real libmpv pictures | ui,egui,player,libmpv,screenshot,test,text | 2026-12-31 | 2.5/T8 | -
C0053 | Style and icon checks over all of src: allowed lines with a reason, finding pub code only tests use | ui,egui,style-check,test,dead-code | 2026-12-31 | 2.5/T9 | -
C0054 | Local results at every letter, server answers join without moving cards | search,ui,cache,profiles,concurrency,secrets | 2026-12-31 | 2.5/T17 | -
C0055 | Home drawn from disk at start, refreshed without moving under the mouse | start,cache,ui,egui,scroll,profiles,secrets,test | 2026-12-31 | 2.5/T16 | -
C0056 | Series sheet opened on the episode reached, late answers never undo the user | series,seasons,episodes,cache,ui,concurrency,profiles,test | 2026-12-31 | 2.5/T15 | -
C0057 | Prepare a debrid stream ahead of Play within AIOStreams and TorBox limits | streams,aiostreams,torbox,http,rate-limit,test | 2026-12-31 | 2.5/T14 | -
C0058 | Side by side before and after pictures; album scenes overwritten by background answers; close button lost in a scrolled window | ui,egui,screenshot,verify,scroll | 2026-12-31 | 2.5/T10 | -
C0059 | A UI test that fails now and then: wait for every server message it asserts | test,flaky,race,ui,mock | 2026-12-31 | 2.5/T11 | -
C0060 | Rebuild the approved pictures of the 2.5 screens, 2.6 badges and 2.7 poster labels from the album | ui,egui,screenshot,verify,badge,posters,labels | 2026-12-31 | 2.5/T12 | -
C0061 | Sizes that follow the window; album pictures at 1920x1080 and 2560x1440 | ui,egui,layout,posters,screenshot,test | 2026-12-31 | 2.5/T18 | -
C0062 | Right-click menu whose entries depend on a server answer; card lit under its own menu | ui,egui,menu,aiostreams,profile,test | 2026-12-31 | 2.5/T19 | -
C0063 | What preparing a stream really saves: mpv openings, seeks and address kinds | streams,mpv,aiostreams,timing,playback,debrid | 2026-12-31 | 2.5/T20 | -
C0064 | Titles found on TMDB while typing, opened by a computed AIOStreams id | search,tmdb,aiostreams,jellyfin,ids,filters,concurrency | 2026-12-31 | 2.5/T22 | -
C0065 | Decide sizes of badges and icons with an HTML sheet beside the reference SVGs, before the brief | ui,svg,badge,screenshot,brief | 2026-12-31 | 2.6/T4 | -
C0066 | Per-row work repeated at every frame: measure against an old commit, then keep it beside a clone of the list | ui,egui,timing,speed,cache,test | 2026-12-31 | 2.6/T5 | -
C0067 | Date limit tests that pass for the wrong reason: choose today, then break each rule | test,date,limits,mutation,brief | 2026-12-31 | 2.7/T1 | -
C0068 | A timing that never draws what it measures; a test of the app's start in a child process | test,timing,speed,environment,config,flaky | 2026-12-31 | 2.7/T3 | -
C0069 | One profile's private data once a day: late answers, deletions, no mixing | profiles,concurrency,cache,privacy,jellyfin,test | 2026-12-31 | 2.7/T4 | -
C0070 | Answers of a second source kept on disk: failed is not nothing, late writes, posters in view | tmdb,cache,concurrency,queue,profiles,egui,timing,test | 2026-12-31 | 2.7/T5 | -
C0071 | Tests that fail only in the full run: late manifest, count at a pause; album pictures with watched films and TMDB | test,flaky,concurrency,tmdb,screenshot,verify | 2026-12-31 | 2.7/T6 | -
C0072 | Player track menus: raw libmpv track-list data, pure entry rules, test MKV with forced and 5.1 tracks | player,libmpv,track-list,audio,subtitles,ffmpeg,test | 2027-01-01 | 2.7/T9 | -
C0073 | Film awards from Wikidata by IMDb id, and how to check the list against Wikipedia | wikidata,wikipedia,oscar,awards,labels,script,verify | 2027-01-01 | 2.7/T10 | -
C0074 | Small icons drawn with egui shapes, and new season, miniseries and weekly ranking from TMDB | egui,icons,ui,tmdb,labels,test,flaky | 2027-01-01 | 2.7/T11 | -
