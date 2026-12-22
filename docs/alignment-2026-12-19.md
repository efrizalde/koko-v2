# Alignment audit — 2026-12-19

> Status note (re-audited 2026-12-22 against integration
> HEAD `3cf5bd9`; CI is 10 jobs including `cargo-deny`
> (CI run 50764847410 failed only the measure-idle
> D-state flake, fix pushed, re-verify pending;
> round 123 merged at HEAD `3cf5bd9` — docs95 `5c52a8b`,
> tests107 `a1e2fce` (hold shell one-shots over
> offline drops; data 1026->1029 tests),
> testscore97 `cb41d94` (mask run/exec wrapper
> producers; core 703->704 tests), quality62
> `e65a474` (validate PE optional header and data
> directories; test-scripts 1839->1878 checks);
> seeded transcript recapture still owed after `241620e`
> (and `8adacde`); picker recapture still owed after
> picker-parity `d56d58e`/`fa3c253`; model-picker seeded
> 91.22 light / 91.64 dark pre-picker-parity
> (MVP 50858931699); CI on `3cf5bd9` pending at audit
> time, result not claimed; prior CI run 51051292025
> at `d68312f` success, superseding its not-claimed note;
> honest estimate ~89-91%, not verified 90++,
> not release-ready, single-file `koko.exe` + unsigned
> installer device-untested by Grope (device test zero);
> round 122 merged at HEAD `d68312f` — docs94 `d6ede77`,
> tests106 `311bfaf` (hold share base and one-shots
> over offline drops; data 1022->1026 tests),
> testscore96 `f9be82a` (mask nested, env-split,
> literal-flag producers; core 702->703 tests);
> seeded transcript recapture still owed after `241620e`
> (and `8adacde`); picker recapture still owed after
> picker-parity `d56d58e`/`fa3c253`; model-picker seeded
> 91.22 light / 91.64 dark pre-picker-parity
> (MVP 50858931699); CI on `d68312f` not claimed at
> audit time; prior CI run 50997111208
> at `fb12c94` 9/10 success, macos cancelled
> (runner capacity), superseding its pending note;
> honest estimate ~89-91%, not verified 90++,
> not release-ready, single-file `koko.exe` + unsigned
> installer device-untested by Grope (device test zero);
> round 121 merged at HEAD `fb12c94` — docs93 `f0ea992`,
> tests105 `8da876c` (settle concurrent shares per
> call, offline retry; data 1019->1022 tests),
> testscore95 `cacbed4` (mask whole-argument-quoted
> producer flags; core 701->702 tests), quality61
> `fbbdfe1` (validate every PE section, not just
> entry; test-scripts 1826->1839 checks);
> seeded transcript recapture still owed after `241620e`
> (and `8adacde`); picker recapture still owed after
> picker-parity `d56d58e`/`fa3c253`; model-picker seeded
> 91.22 light / 91.64 dark pre-picker-parity
> (MVP 50858931699); CI on `fb12c94` pending at audit
> time, result not claimed; prior CI run 50978680229
> at `6fe3726` 9/10 success, macos cancelled
> (capacity), superseding its pending note;
> honest estimate ~89-91%, not verified 90++,
> not release-ready, single-file `koko.exe` + unsigned
> installer device-untested by Grope (device test zero);
> round 120 merged at HEAD `6fe3726` — docs92 `f66d86f`,
> tests104 `3eec96a` (host-reported busy rows and
> mixed share guards; data 1016->1019 tests),
> testscore94 `8fd4053` (mask cue, dhall,
> consul-template, and build-tool defines in secret
> commands; core 699->701 tests), quality60
> `ae3920d` (unowned-bytes and fake-CFF font silent
> passes closed; test-scripts 1826 checks);
> seeded transcript recapture still owed after `241620e`
> (and `8adacde`); picker recapture still owed after
> picker-parity `d56d58e`/`fa3c253`; model-picker seeded
> 91.22 light / 91.64 dark pre-picker-parity
> (MVP 50858931699); CI on `6fe3726` pending at audit
> time, result not claimed; prior CI run 50977299219
> at `3f164d6` success and CI run 50971538458
> at `b24277c` success (superseding its pending
> note); honest estimate ~89-91%, not verified 90++,
> not release-ready, single-file `koko.exe` + unsigned
> installer device-untested by Grope (device test zero);
> round 119 merged at HEAD `b24277c` — docs91 `ba97c0d`,
> tests103 `c73f980` (settings busy guards update-all/
> revoke-all/join/login; data 1011->1016 tests),
> testscore93 `6e36bde` (mask ansible debug and
> jsonnet -e producer values in secret commands;
> core 698->699 tests);
> seeded transcript recapture still owed after `241620e`
> (and `8adacde`); picker recapture still owed after
> picker-parity `d56d58e`/`fa3c253`; model-picker seeded
> 91.22 light / 91.64 dark pre-picker-parity
> (MVP 50858931699); CI on `b24277c` pending at audit
> time, result not claimed; prior CI run 50964672242
> at `bbd8ec7` success 10/10 (superseding its pending
> note); honest estimate ~89-91%, not verified 90++,
> not release-ready, single-file `koko.exe` + unsigned
> installer device-untested by Grope (device test zero);
> round 118 merged at HEAD `bbd8ec7` — docs90 `cf75529`,
> tests102 `4fb33c8` (settings busy guards and offline
> presses; data 1005->1011 tests), testscore92 `5bbc30c`
> (mask supplied-variable producer values in secret
> commands; core 697->698 tests), quality59 `7de83cf`
> (summary-table and png metadata silent passes closed;
> test-scripts 1772 checks);
> seeded transcript recapture still owed after `241620e`
> (and `8adacde`); picker recapture still owed after
> picker-parity `d56d58e`/`fa3c253`; model-picker seeded
> 91.22 light / 91.64 dark pre-picker-parity
> (MVP 50858931699); CI on `bbd8ec7` pending at audit
> time, result not claimed; prior CI run 50957910522
> at `51b4f1b` success (superseding its pending note);
> honest estimate ~89-91%, not verified 90++, not
> release-ready, single-file `koko.exe` + unsigned
> installer device-untested by Grope (device test zero);
> round 117 merged at HEAD `51b4f1b` — docs89 `f766d8e`,
> tests101 `a2cba2b` (act/record/offline double-press
> guards; data 999->1005 tests), testscore91 `e3c27be`
> (mask conditional-define producer values in secret
> commands; core 696->697 tests);
> seeded transcript recapture still owed after `241620e`
> (and `8adacde`); picker recapture still owed after
> picker-parity `d56d58e`/`fa3c253`; model-picker seeded
> 91.22 light / 91.64 dark pre-picker-parity
> (MVP 50858931699); CI on `51b4f1b` pending at audit
> time, result not claimed; prior CI run 50951908314
> at `e294de8` 9/10 jobs pass, macos-latest cancelled
> (runner capacity), not a code failure
> (superseding its pending note);
> honest estimate ~89-91%, not verified 90++, not
> release-ready, single-file `koko.exe` + unsigned
> installer device-untested by Grope (device test zero);
> round 116 merged at HEAD `e294de8` — docs88 `0bafe80`,
> tests100 `fad010c` (request-card submit double-press
> guarded; data 992->999 tests), testscore90 `911d052`
> (mask template, small, nested, and lisp producers in
> secret commands; core 694->696 tests), quality58
> `34fd1d1` (degenerate glyph and png metadata silent
> passes closed; test-scripts 1647 checks);
> seeded transcript recapture still owed after `241620e`
> (and `8adacde`); picker recapture still owed after
> picker-parity `d56d58e`/`fa3c253`; model-picker seeded
> 91.22 light / 91.64 dark pre-picker-parity
> (MVP 50858931699); CI on `e294de8` pending at audit
> time, result not claimed; prior CI run 50948288605
> at `9aaa79a` 9/10 jobs pass, macos-latest never
> acquired a runner (capacity), not a code failure
> (superseding its pending note);
> honest estimate ~89-91%, not verified 90++, not
> release-ready, single-file `koko.exe` + unsigned
> installer device-untested by Grope (device test zero);
> round 115 merged at HEAD `9aaa79a` — docs87 `7452bef`,
> tests99 `59beb0d` (dialog confirm double-press creates
> guarded; data 985->992 tests), testscore89 `3f465e3`
> (mask format, dc/bc, database, and bare-ruby producers
> in secret commands; core 691->694 tests); quality58
> scripts slice still in flight uncommitted, not merged;
> seeded transcript recapture still owed after `241620e`
> (and `8adacde`); picker recapture still owed after
> picker-parity `d56d58e`/`fa3c253`; model-picker seeded
> 91.22 light / 91.64 dark pre-picker-parity
> (MVP 50858931699); CI on `9aaa79a` pending at audit
> time, result not claimed; prior CI run 50938394496
> success all 10 jobs at `702101e` (superseding its
> pending note); MVP build 50931866960 success
> (superseding its in-progress note; seeded recapture
> measurement after pad 3 / margin not yet claimed);
> honest estimate ~89-91%, not verified 90++, not
> release-ready, single-file `koko.exe` + unsigned
> installer device-untested by Grope (device test zero);
> round 114 merged at HEAD `702101e` onto concurrent
> transcript `241620e` (prose wrapper margin keeps
> 135px pitch; CI run 50931827551 success at
> `241620e`) — docs86 `10544c2`, tests98 `578e9ba`
> (queue settles scoped to their own thread; data
> 982->985 tests), testscore88 `52302a6` (mask
> transliteration, multi-heredoc, and expansion
> producers in secret commands; core 687->691
> tests), quality57 `b827d93` (outline-less font
> and profile-meta silent passes closed;
> test-scripts 1566->1606); seeded transcript
> recapture still owed after `241620e` (and
> `8adacde`); picker recapture still owed after
> picker-parity `d56d58e`/`fa3c253`; model-picker
> seeded 91.22 light / 91.64 dark pre-picker-parity
> (MVP 50858931699); CI on `702101e` pending at
> audit time, result not claimed; prior CI run
> 50931180843 success all 10 jobs at `86e75d2`
> (superseding its in-progress note); MVP build
> 50931866960 in progress at audit time, result
> not claimed; prior MVP build 50925660299 success
> at `8adacde` (seeded recapture measurement after
> pad 3 / margin not yet claimed); honest estimate
> ~89-91%, not verified 90++, not release-ready,
> single-file `koko.exe` + unsigned installer
> device-untested by Grope (device test zero);
> round 113 merged at HEAD `86e75d2` — docs85 `b0df662`,
> tests97 `9268000` (queue ops delivered while thread
> away settle; data 978->982 tests), testscore87
> `dbe21fb` (mask chr, heredoc, sed, and quote-concat
> producers in secret commands), quality56 `04f7c8d`
> (unrenderable-font and colour-meta silent passes
> closed; test-scripts 1515->1566); transcript
> `8adacde` (prose wrapper pad 7->3; seeded recapture
> MVP 50914784907 at pad 7 measured transcript light
> 90.81->90.64, glyphs 4px low) already on integration
> before round 113; seeded transcript recapture still
> owed after `8adacde`; picker recapture still owed
> after picker-parity `d56d58e`/`fa3c253`; model-picker
> seeded 91.22 light / 91.64 dark pre-picker-parity
> (MVP 50858931699); CI run 50931180843 in progress
> at `86e75d2` at audit time, result not claimed;
> prior CI run 50921487537 success all 10 jobs at
> `c1738aa` (superseding its in-progress note); MVP
> build 50925660299 success at `8adacde` (seeded
> recapture measurement after pad 3 not yet claimed);
> prior MVP build 50914784907 success at `950c210`;
> honest estimate ~89-90%, not verified 90++, not
> release-ready, single-file `koko.exe` + unsigned
> installer device-untested by Grope (device test zero);
> round 112 merged at `d4d00a2`, then transcript
> slice merged at HEAD `c1738aa` — docs84 `2afbbfb`,
> tests96 `5faf480` (settings-ui load race, queue
> ghost, and failed steer settle; data 971->978
> tests), testscore86 `aceeec4` (mask interpreter
> producer literals in secret commands; core 683
> tests), quality55 `4fe0373` (grouped-count and
> PNG-meta silent passes closed; test-scripts
> 1515/1515); transcript `7732338` (prose baseline
> pad on a wrapper column) merged via `950c210`;
> seeded recapture MVP 50900361869 measured
> transcript 90.81/90.73 light/dark (up from
> 90.21/90.11 pre-parity2), recapture still owed
> after `7732338`; picker-parity `d56d58e`/`fa3c253`
> merged earlier at `c212da2`, picker recapture
> still owed; model-picker seeded 91.22 light /
> 91.64 dark pre-picker-parity (MVP 50858931699);
> CI run 50921487537 in progress at `c1738aa`
> at audit time, result not claimed; prior CI
> run 50914762564 success all 10 jobs at
> `950c210` and CI run 50911012471 success all
> 10 jobs at `584dd7f` (superseding its
> in-progress note); MVP build 50914784907 in
> progress at `950c210` at audit time, result
> not claimed; prior MVP build 50858931699
> success at `53d32d0`; honest estimate ~89-90%,
> not verified 90++, not release-ready,
> single-file `koko.exe` + unsigned installer
> device-untested by Grope (device test zero);
> round 111 merged at `584dd7f` — docs83 `cb2714e`,
> tests95 `4b36558` (shell load, cleared drafts, and
> queue acks settle; data 958->971 tests),
> testscore85 `bff01b6` (mask secret-command and
> substitution echo literals),
> quality54 `950623b` (quoted-marker silent passes
> closed; test-scripts 1492/1492);
> transcript-parity2 merged earlier at `dbf142f` —
> `0ec03d9` (column offset, prose baseline, footer
> ink, rail) + `242b0e9` (seed previous turn the
> reference frames); transcript recapture still
> owed after it (last seeded 90.21/90.11
> light/dark pre-parity2, MVP 50858931699);
> picker-parity `d56d58e`/`fa3c253` merged earlier
> at `c212da2`, picker recapture still owed;
> model-picker seeded 91.22 light / 91.64 dark
> pre-picker-parity (MVP 50858931699);
> CI run 50911012471 in progress at `584dd7f`
> at audit time, result not claimed; prior CI
> run 50904597736 success all 10 jobs at
> `dbf142f` (superseding its in-progress note);
> MVP build 50858931699 success at `53d32d0`;
> honest estimate ~89-90%, not verified 90++,
> not release-ready, single-file `koko.exe` +
> unsigned installer device-untested by Grope
> (device test zero);
> round 110 merged at `b2f3312` — docs82 `636d81c`,
> tests94 `e8f11b8` (tray edits and composer load
> race settle; data 949->958 tests),
> testscore84 `059fd63` (mask opaque URL usernames
> and passcommand env echoes),
> quality53 `c7f5853` (quoted-text silent passes
> closed; test-scripts 1477/1477);
> transcript-parity2 merged at `dbf142f` —
> `0ec03d9` (column offset, prose baseline, footer
> ink, rail) + `242b0e9` (seed previous turn the
> reference frames); transcript recapture still
> owed after it (last seeded 90.21/90.11
> light/dark pre-parity2, MVP 50858931699);
> picker-parity `d56d58e`/`fa3c253` merged earlier
> at `c212da2`, picker recapture still owed;
> model-picker seeded 91.22 light / 91.64 dark
> pre-picker-parity (MVP 50858931699);
> CI run 50904597736 in progress at `dbf142f`
> at audit time, result not claimed; prior CI
> run 50902392374 success all 10 jobs at
> `b2f3312`; CI run 50895748941 at `5a2bb2f`
> ended 9/10 success, macos cancelled
> (superseding its in-progress note);
> MVP build 50858931699 success at `53d32d0`;
> honest estimate ~89-90%, not verified 90++,
> not release-ready, single-file `koko.exe` +
> unsigned installer device-untested by Grope
> (device test zero);
> round 109 merged at `5a2bb2f` — docs81 `c4b26ae`,
> tests93 `79627a7` (composer sends killed by a
> socket drop settle: draft create, plain send, and
> hand-off; data 943->949 tests),
> testscore83 `e8f219d` (mask more stdin-fed and
> password-command secrets; core 674),
> quality52 `30dc67f` (verdict/roman/spliced-line
> silent passes closed; test-scripts 1451/1451);
> picker-parity `d56d58e`/`fa3c253` merged earlier
> at `c212da2`, picker re-capture owed;
> transcript parity still not re-captured after
> transcript-delta `373199a` (last seeded ~85.5%
> remains the largest gap); model-picker seeded
> 91.22 light / 91.64 dark pre-picker-parity
> (MVP 50858931699), re-capture owed;
> CI run 50895748941 in progress at `5a2bb2f`
> at audit time, 8/10 pass, Release scripts +
> macos pending, result not claimed; prior round
> 108 CI run 50887780394 success all 10 jobs at
> `e38ac02` (superseding its in-progress note);
> MVP build 50858931699 success at `53d32d0`;
> honest estimate ~89-90%, not verified 90++,
> not release-ready, single-file `koko.exe` +
> unsigned installer device-untested by Grope
> (device test zero);
> round 108 merged at `e38ac02` — docs80 `39e7198`,
> tests92 `c128fb1` (edits made during editor saves
> kept: dock autosave, M8 editor, commit draft;
> data 943 tests),
> testscore82 `4e266b2` (mask stdin-piped echo
> secrets in more forms);
> picker-parity merged before that at `c212da2`;
> quality52 not landed at `e38ac02`;
> transcript parity still not re-captured after
> transcript-delta `373199a` (last seeded ~85.5%
> remains the largest gap); model-picker seeded
> 91.22 light / 91.64 dark pre-picker-parity
> (MVP 50858931699), re-capture owed;
> CI run 50887780394 in progress at `e38ac02`,
> result not claimed; CI run 50880897834 success
> all 10 jobs at `c212da2` (superseding the
> 50880583602-pending note, itself success at
> `a0fdff3`); MVP build 50858931699 success at
> `53d32d0`; honest estimate ~89-90%, not
> verified 90++, not release-ready, single-file
> `koko.exe` + unsigned installer device-untested
> by Grope (device test zero);
> round 107 merged at `a0fdff3` — docs79 `4909fc9`,
> tests91 `70b88eb` (row, dock, and retry
> double-press mutation guards; data 935 tests),
> testscore81 `279f2da` (mask storage/mail admin
> and provider token forms; core 667);
> picker-parity merged at `c212da2` — `d56d58e`
> (model picker matched to reference panel: 140px
> agent column + divider, effort slider, boxed
> Ctrl chips, hover/favorite stars) + `fa3c253`
> (seed stored composer defaults for captures);
> quality52 not landed at `c212da2`;
> transcript parity still not re-captured after
> transcript-delta `373199a` (last seeded ~85.5%
> remains the largest gap); model-picker seeded
> 91.22 light / 91.64 dark pre-picker-parity
> (MVP 50858931699), re-capture owed;
> CI run 50880583602 pending at `a0fdff3`, result
> not claimed; last claimed CI run 50860321930
> success all 10 jobs at `0bf9c23`; MVP build
> 50858931699 success at `53d32d0`; honest
> estimate ~89-90%, not verified 90++, not
> release-ready, single-file `koko.exe` + unsigned
> installer device-untested by Grope (device
> test zero);
> round 106 merged at `0a90028` — docs78 `a5f9c8a`,
> tests90 `78fbb98` (in-flight mutation guards for
> tidy snooze, members retry, scan confirm, editor
> save; M8CallDone clears only its own error
> generation; data 929 tests),
> testscore80 `4b5d0e1` (mask admin command, snmpd,
> torrc secret forms; core 665);
> quality52 still in flight, not landed;
> picker-parity still unmerged;
> transcript parity still not re-captured after
> transcript-delta `373199a` (last seeded ~85.5%
> remains the largest gap);
> CI run 50860321930 success all 10 jobs at
> `0bf9c23`; MVP build 50858931699 success at
> `53d32d0`; honest estimate
> ~89-90%, not verified 90++, not release-ready,
> single-file `koko.exe` + unsigned installer
> device-untested by Grope (device test zero);
> round 105 merged at `0bf9c23` — docs77 `99e7fd8`,
> tests89 `10f6ef3` (tidy and members mutations settle
> on their own answer; data 922 tests),
> testscore79 `e745c91` (mask sentinel, pulumi, ssm,
> cracker secret forms; core 663),
> quality51 `9e892f2` (separator/summary/comment
> silent passes closed; test-scripts 1414);
> mvp-verify-sigpipe `28e4ebd` also landed (stop
> SIGPIPE failing real MVP bundles);
> transcript parity still not re-captured after
> transcript-delta `373199a` (last seeded ~85.5%
> remains the largest gap);
> CI run 50860321930 success all 10 jobs at
> `0bf9c23`; MVP build 50858931699 was in progress,
> prior MVP 50850832381 failed; honest estimate
> ~89-90%, not verified 90++, not release-ready,
> single-file `koko.exe` + unsigned installer
> device-untested by Grope (device test zero);
> round 104 merged at `8e1ba72` — docs76 `ed2cc46`,
> tests88 `c9d2406` (editor saves settle only on
> their own answer; data 914 tests),
> testscore78 `1762a63` (mask plist, tuple, digest,
> pgpass secret forms; core 661),
> quality50 `ef1177c` (escaped YAML keys decoded in
> perf coverage; test-scripts 1362);
> transcript-delta `373199a` (spacer, bubble pitch,
> icon size/colour) already landed in round 103,
> transcript parity still not re-captured after it
> (last seeded ~85.5% remains the largest gap);
> CI run 50850054291 success all 10 jobs at
> `8e1ba72`; honest estimate ~89-90%, not verified
> 90++, not release-ready, single-file `koko.exe` +
> unsigned installer device-untested by Grope
> (device test zero);
> round 103 merged at `aa73c17` — docs75 `eb1385a`,
> tests87 `7866b5f` (uploads settle by copy path, not
> reused label; data 902->907 on its branch),
> testscore77 `e133fff` (mask define, char-array,
> passphrase, hash secret forms; core 659),
> quality49 `d6a7d1c` (perf fixture line gated in
> check-perf-medians; test-scripts 1356);
> transcript-delta `ce2e290` landed just before
> (`373199a` spacer, bubble pitch, icon size/colour;
> `be9c696` composer chip falls back to thread
> provider), transcript parity not re-captured after
> it (last seeded ~85.5% remains the largest gap);
> CI run 50843183185 success all 10 jobs at
> `aa73c17`; honest estimate ~89-90%, not verified
> 90++, not release-ready, single-file `koko.exe` +
> unsigned installer device-untested by Grope
> (device test zero);
> round 102 merged at `40a206a` — docs74 `6107ad5`,
> tests86 `8aa2ac8` (settle wrong-slot map, split
> shared problem lines; data 902 tests),
> testscore76 `17fb5fb` (mask operator, call,
> command, labelled secret forms; core 654),
> quality48 `aa7b60b` (installer version defaults
> gated in check-version);
> CI run 50833734044 (9/10 pass, macOS job failed
> with no runner/steps after 15m queue, rerun
> requested) at `40a206a`; transcript ~85.5%
> remains the largest parity gap; honest estimate
> ~89-90%, not verified 90++, not release-ready,
> single-file `koko.exe` + unsigned installer
> device-untested by Grope (device test zero);
> round 101 merged at `9a114dd` — docs73 `475ddb6`,
> tests85 `eaa1f74` (account.usage failures settle,
> dead accounts.offers slot deleted; data 897 tests),
> testscore75 `8495632` (mask setter, labelled-id,
> obfuscated secret forms; core 649),
> quality47 `93c1ab6` (verdict/grouped-count
> silent passes closed; test-scripts +17 checks);
> CI run 50826809351 success all 10 jobs at
> `9a114dd`; transcript ~85.5% remains the largest
> parity gap; honest estimate ~89-90%, not verified
> 90++, not release-ready, single-file `koko.exe` +
> unsigned installer device-untested by Grope
> (device test zero);
> round 100 merged at `7b5af4e` — docs72 `f55e8a2`,
> tests84 `2dafa78` (settle unreadable info,
> activity, reclaim answers; data 892 tests),
> testscore74 `239e671` (mask builder, stdin,
> wifi, encoded secret forms; core 644),
> quality46 `bce997d` (font face identity
> silent passes closed; test-scripts 1315);
> CI run 50819233440 success all 10 jobs at
> `7b5af4e`; transcript ~85.5% remains the largest
> parity gap; honest estimate ~89-90%, not verified
> 90++, not release-ready, single-file `koko.exe` +
> unsigned installer device-untested by Grope
> (device test zero);
> round 99 merged at `1513bbd` — docs71 `cc5e42d`,
> tests83 `2568810` (settle answers naming the
> wrong slot; data 885 tests),
> testscore73 `70d094f` (mask split and
> concatenated secret values; core 640),
> quality45 `7a8042d` (collect-artifacts
> identity gates; test-scripts 1299),
> mdcomplete merged `e43096a` (markdown link
> fork tests on Windows); CI run 50808588508
> success all 10 jobs at `1513bbd`;
> transcript ~85.5% remains the largest
> parity gap; honest estimate ~89-90%, not verified
> 90++, not release-ready, single-file `koko.exe` +
> unsigned installer device-untested by Grope
> (device test zero);
> round 98 merged at `81b98fa` — docs70 `f261e72`,
> tests82 `ce0c2ea` (settle malformed visual,
> schedule, catalog answers; data 875 tests),
> testscore72 `f8a997b` (mask command-led and
> nmcli credential forms; core 638),
> quality44 `e5334af` (ELF/Mach-O/installer
> identity silent passes closed; test-scripts
> 1271); CI run 50801989420 success all 10 jobs
> at `81b98fa`;
> transcript ~85.5% remains the largest
> parity gap; honest estimate ~89-90%, not verified
> 90++, not release-ready, single-file `koko.exe` +
> unsigned installer device-untested by Grope
> (device test zero);
> round 97 merged at `bf01c88` — docs69 `2b76043`,
> tests81 `7d38b1c` (settle malformed onboarding
> answers like failures; data 868 tests),
> testscore71 `bda3d14` (Huawei/H3C and WEP
> space-separated privacy leaks; core 637),
> quality43 `0df3399` (logic-dll export silent
> passes closed; test-scripts 1224); CI run
> 50792566759 success all 10 jobs at `bf01c88`;
> transcript ~85.5% remains the largest
> parity gap; honest estimate ~89-90%, not verified
> 90++, not release-ready, single-file `koko.exe` +
> unsigned installer device-untested by Grope
> (device test zero);
> round 96 merged at `8760d09` — docs68 `106ab6b`,
> tests80 `624d6e2` (invalidate cleared searches,
> settle malformed verdicts; data 862 tests),
> testscore70 `56e0b89` (network-device
> space-separated privacy leaks; core 635),
> quality42 `a71250d` (font-face structure/set
> silent passes closed; test-scripts 1202); CI run
> 50786137011 success all 10 jobs at `8760d09`,
> superseding the rerun-pending/not-claimed-green
> note; transcript ~85.5% remains the largest
> parity gap; honest estimate ~89-90%, not verified
> 90++, not release-ready, single-file `koko.exe` +
> unsigned installer device-untested by Grope
> (device test zero);
> round 95 merged at `ac3d219` — docs67 `bf4070d`,
> tests79 `147412a` (malformed settings answers settle
> like failures; data 857 tests), testscore69 `88c18dd`
> (structured credential format privacy leaks; core 630),
> quality41 `437a2e0` (fakedaemon/text-chunk silent
> passes closed; test-scripts 1179, superseding the
> quality40 unmerged/dirty note); CI run 50778325009
> failed the Rust job on clippy `too_many_lines`, fixed
> at `b58b8d2`, rerun pending — not claimed green (last
> green CI run 50772530653 success all 10 jobs at
> `77cf887`); transcript ~85.5% remains the largest
> parity gap; honest estimate ~89-90%, not verified
> 90++, not release-ready, single-file `koko.exe` +
> unsigned installer device-untested by Grope (device
> test zero);
> round 94 merged at `77cf887` — docs66 `c759e6f`,
> tests78 `0202725` (malformed shell answers settle like
> failures instead of leaving pending/loading state stuck;
> data 851 tests), testscore68 `b33e5ae`
> (hash/JWE/provider/path-token privacy leaks; core 629);
> CI run 50772530653 success all 10 jobs (the measure-idle
> D-state flake fix `22234bc` re-verified green, superseding
> the round-66 re-verify-pending note);
> transcript ~85.5% remains the largest parity gap;
> honest estimate ~89-90%, not verified 90++, not
> release-ready, single-file `koko.exe` + unsigned
> installer device-untested by Grope (device test
> zero); quality40 scripts slice still unmerged/dirty;
> round 93 merged — docs65 `fd1e0d6`, tests77 `27ed320`
> (terminals subscribe-on-list landed: terminals found by
> `terminals.list` subscribe once, already-subscribed never
> re-asked, refused/disconnect/close clear + stale so the
> next list retries; stopped settles, exited never
> resurrected), testscore67 `0644ab2`
> (provider/payment/labelled-code privacy leaks);
> popover-host-placement `cc17b06` (`ebdf6fa`: model picker
> restored to 404px border-box, workspace-card
> `overflow="hidden"` dropped so picker/completion
> popovers paint unclipped over the title bar — the 322px
> cap and its y=331 reading superseded, clipping at the
> card top edge y=47 was the real divergence);
> idle-flake fix `22234bc` (retry idle sleeper sample on
> transient D state); CI run 50764847410 failed only the
> measure-idle D-state flake, fix pushed, re-verify
> pending (last green CI run 50757086124 success 10/10 at
> `d73ced7`); MVP run 50765089914 in progress at audit
> start, no result claimed;
> transcript ~85.5% remains the largest parity gap;
> honest estimate ~89-90%, not verified 90++, not
> release-ready, single-file `koko.exe` + unsigned
> installer device-untested by Grope (device test
> zero);
> round 92 merged at `d73ced7` — docs64 `f433459`,
> tests76 `d46bd8e` (terminals failure surfacing landed:
> `terminals.create`/`input`/`subscribe` failures now
> toast, input line restored/named unsent, subscribe
> marks its buffer; superseding the round-91 error-
> surface-owed note), testscore66 `e1c5c19`
> (signature/session-id/form/name-value privacy leaks);
> transcript ~85.5% remains the largest parity gap;
> honest estimate ~89-90%, not verified 90++, not
> release-ready, single-file `koko.exe` + unsigned
> installer device-untested by Grope (device test
> zero);
> round 91 merged at `0d94ce7` — docs63 `711fa8e`,
> tests75 `66df0fc` (archive/undo per-thread generation
> slots, `projects.update` failure resync, onboarding
> sign-in tagged + toast; `terminals.create`/`input`/
> `subscribe` silent failures noted, error surface
> still owed; data 835 tests), testscore65 `124acf5`
> (cli/netrc/webhook/presigned privacy leaks; core 623
> tests); MVP run 50748380465 success on `e4cd8d1`
> (superseding the round-90 in-progress claim);
> transcript ~85.5% remains the largest parity gap;
> honest estimate ~89-90%, not verified 90++, not
> release-ready, single-file `koko.exe` + unsigned
> installer device-untested by Grope (device test
> zero);
> round 90 merged at `4a90978` — docs62 `9947056`,
> tests74 `16936d5` (dead archive/merge/exit/revert
> answers fold; data 831 tests), testscore64
> `bf17019` (walrus/annotation/object/xml privacy
> leaks, cli auth; core 619 tests); MVP run
> 50748380465 in progress at audit start, no result
> claimed; quality40 scripts slice still dirty/in
> flight, not merged; transcript ~85.5% remains the
> largest parity gap; honest estimate ~89-90%, not
> verified 90++, not release-ready, single-file
> `koko.exe` + unsigned installer device-untested
> by Grope (device test zero);
> round 89 merged at `e4cd8d1` — docs61 `75ea4b3`,
> tests73 `e3aace6` (PR detail scoped by project,
> dead `machines.info` call dropped, superseding the
> round-88 noted-not-fixed claim; data 826 tests),
> testscore63 `582ca42` (json/xml/block privacy
> leaks, scheme and session shapes; core 616 tests);
> MVP run 50740258258 in progress at audit start, no
> result claimed (prior MVP run 50724873513 success);
> quality40 scripts slice still in flight, not
> merged; transcript ~85.5% remains the largest
> parity gap; honest estimate ~89-90%, not verified
> 90++, not release-ready, single-file `koko.exe` +
> unsigned installer device-untested by Grope
> (device test zero);
> round 88 merged at `78ea8c2` — docs60 `95e5fc2`,
> tests72 `9e65f50` (stale slot answers drop on
> remaining surfaces; +5 data tests), testscore62
> `f280c64` (json/cookie/auth privacy leaks,
> quoted-key secret catch; +2 core tests); MVP run
> 50740258258 in progress at audit start, no result
> claimed (prior MVP run 50724873513 success);
> quality40 scripts slice still dirty/in flight, not
> merged; `settings.machines.info` dead call noted,
> not fixed in this docs round; transcript ~85.5%
> remains the largest parity gap; honest estimate
> ~89-90%, not verified 90++, not release-ready,
> single-file `koko.exe` + unsigned installer
> device-untested by Grope (device test zero);
> round 87 merged at `e5f721f` — docs59 `8718103`,
> tests71 `202bc64` (stale dialog mutation answers
> drop; data 807->815 tests), testscore61 `7c6c1e8`
> (auth/url/jwt privacy leaks; core 605->612 tests),
> plus main-chat transcript-pitch `98155e4` +
> popover-fit `a07ba12` merged at `d684a15`; MVP run
> 50740258258 in progress at audit on `d684a15`, no
> result claimed (prior MVP run 50724873513 success);
> quality40 scripts slice still dirty/in flight, not
> merged; transcript ~85.5% remains the largest parity
> gap; honest estimate ~89-90%, not verified 90++,
> not release-ready, single-file `koko.exe` + unsigned
> installer device-untested by Grope; round 86 merged
> at `b26eb5c` — docs58 `7b938ca`,
> testscore60 `342114e` (foreign events, split utf8,
> privacy value leaks), tests70 `0d8c11e` (stale
> projects.add picker answers drop); MVP run
> 50724873513 success; popover/transcript-pitch
> then in flight (landed round 87, above);
> round 85 merged at `2e40413`
> — docs57 `25a1b7e`,
> testscore59 `2271ea6` (sigma fold, table escapes,
> ghost terminal toast), tests69 `e0d5753`
> (stale list/status answers drop); round 84 merged
> at `935ca56` — docs56 `568c081`,
> testscore58 `e6ffaf9` (seed dedupe, skill/task
> ties, padded file tokens), tests68 `c5481c2`
> (stale m8 detail answers drop); round 83 merged
> at `3ecc200` — docs55 `e1ed9d5`,
> testscore57 `df8b644` (padded tagged/remaining
> wire words; protocol 171 tests), tests67 `8d3dd47`
> (stale login/secret/scan answers drop; data 794
> tests); round 82 merged at `87f295a` — docs54 `57bf6bf`,
> testscore56 `dc8d317` (padded resaved wire words),
> tests66 `b8669ad` (stale settings/picker generation
> drops; data 790 tests); inline-code chip +
> image-redirect fork slices recorded pending
> recapture/device proof; MVP run 50724873513 in
> progress at audit, no result claimed; round 81
> merged at
> `12660eb` — docs53 `4c00461`,
> testscore55 `58a4e6a` (padded wire words, find order,
> attention tie), tests65 `947815d` (stale surface answers
> drop by generation), plus parity seed alignment
> `c523b79`/`d61f2e7`/`7017d6e` merged `4bad53a`; since
> then inline-code chip fork slice 19 recorded `5c1eb88`
> merged `104b409` (fork branch `feat/code-chip-paint`
> `83ca436e8`; merge to `koko-windows-host` and seeded
> recapture pending) and image-redirect fork tests wired
> `0765fe6` merged `b814ba2` (fork `feat/image-redirects`
> `42765d1f0f` capped redirects; windows-latest proof not
> yet claimed); round 80 — docs52 `74ffbc0`, testscore54
> `ff25558` (blank models/picks, alias shadowing,
> notes count), tests64 `c97a5a6` (settings first
> loads and stale listings settle; data 778 tests,
> core 595 / client 121); round 79 — docs51 `f06418c`, testscore53
> `f49ddf2` (queue order, tie-break tied rows/equal
> seqs), tests63 `89d879f` (detail/preview/handoff
> failures settle; data 774 tests, core 595 / client
> 121); round 78 — docs50, testscore52 `3e5b263`,
> tests62 `62a5993`, then `3651936` fork slice 18
> green MVP proof; round 77 — docs49 `6d203eb`, tests61,
> testscore51, `cb0c385` blank-name fix;
> round 76 — docs48
> `46e93e0`, tests60 `d41008b` failed fetches retry,
> image cache byte-capped, testscore50 `2ef337a` instant
> stamp sorts, search paging edges;
> parity merge `0fb2172` landed the seeded Geist
> capture (`f3136d6`) and numbers (`c5f6b64`) from MVP
> run 50663825220 on integration; quality40 scripts
> slice still dirty/in flight; fork slice 18 landed
> (editor authored fonts `db770b5e98`, inline Svg bound paint `51c85e30e5`,
> baseline verdict `0462d21671`, merged fork head
> `bb30a5e2f7`; recorded `7dbdf76`, MVP fork-tests wired
> `5dfaffa`; MVP run 50701718111 succeeded — first
> success after failures 50689079130, 50692839168,
> and 50696426391 (integration `68a1c0a`, fork head
> `bb30a5e2f7`; seeded Geist sidebar 94.65% /
> 94.58%, transcript 85.48% / 85.40%, composer
> 93.45% / 93.57%, model-picker 90.45% / 91.34%
> light/dark, no parity claim)); honest estimate
> ~89-90%, not verified 90++, device test still zero,
> unsigned
> exe/installer, not release-ready), and
> the Windows carrier preview ships `koko_logic.dll` with
> live refresh, `data:`/`symbol:` image rendering, routed
> text fields, inline Svg + host commands, declared plan
> fetches, and paste/selection/pan/drop handlers; degrade
> mode has since been removed (fork `348a723a19` landed end
> lists, percentage row insets, and decorations, and
> `--check-plan` admission is required with only
> `EXACT_WINDOWS_MODULE` set), and it is still
> untested on a real Windows machine (drag-over dispatch
> landed on fork `82036c8df3`, device-untested; attachment
> upload `body_from` and styled field paint landed on fork
> `8b8171150e`, line-clamp on fork `02147f8d00`, and the
> form label clamp field on fork `09018564b8`, and
> indeterminate progress paint on fork `3576fac7e3`, and
> IME/mid-text editing on fork `a6be2ba2be` (current
> data/logic pin), and authored line-height/letter-spacing
> in DirectWrite labels on fork `b97758dc9f` (host branch;
> seeded bitmap-harness re-score merged (sidebar 94.68% light / 94.62%
> dark, transcript 85.30% / 85.23%, composer 93.64% / 93.75% — bitmap
> floor only, no parity claim; seeded DirectWrite/Geist numbers
> landed at `0fb2172` from MVP run 50663825220 — sidebar
> 94.68% / 94.61%, transcript 85.51% / 85.43%, composer draft
> 93.47% / 93.60%, model-picker 90.45% / 91.36% light/dark,
> mean-delta better than the bitmap floor, still no parity
> claim)), and symbol tint,
> http(s) images, and multi-run DirectWrite measure on
> fork `d68d5e229b` (slice 17, host branch; data/logic pin
> unchanged), all device-untested), and
> the MVP
> artifact now stages the five
> Geist TTFs + `OFL.txt` in `fonts/`, and since `059780a`
> the MVP job builds the host with the `directwrite`
> feature so shipped `koko.exe` paints DirectWrite Geist
> labels (before that fix it painted the bitmap strike and
> never loaded the bundled fonts; a headless boot-shell
> capture rides the MVP job, scratch evidence only, light
> run 50619739256 and light+dark run 50627816742 measured
> with DirectWrite deltas in `docs/exact-fork-plan.md`
> slice 16 — dark connecting mean-delta 1.73 bitmap →
> 1.48 DirectWrite Geist, empty-dark 3.22 → 2.96; the dark
> scratch plan needed its Geist font assets staged beside
> `app.contract` (`582f266`, after run 50624527682 failed
> at lower-font-unreadable) — and the artifact
> now also carries the
> single-file `koko.exe` double-click build (plan, dll, and
> fonts bundled; measured in MVP run 50566195978 at
> `436819b`,
> device-untested) plus `koko-setup.exe`, an unsigned
> per-user Inno Setup installer (merged `4d3db02` in
> `fc2cd5f`, silent install/uninstall tested in CI,
> device-untested by Grope; signing is a Grope decision)
> — not a usable build, not release-ready):
> this is the dated audit that produced the M5–M11
> roadmap. The "what main added" sections are history and
> stand. The forward-looking sections below — Protocol drift
> risk, Stale roadmap status, Proposed sequence, Next
> implementation slice — describe the pre-integration tree
> (baseline `5b745c6`) and are superseded: M5–M9 slices have
> since landed on `feat/integration-m5-m11` (draft PR #11;
> M10 mobile surfaces are deferred per `docs/desktop-first.md`,
> protocol pieces only),
> the protocol crate now carries the requests/settings/dock/
> projects/schedules/notes/tasks methods this audit listed as
> missing, and README no longer claims "Milestone 1 in
> progress" (it states M1–M4 complete, M5–M11 landing, not
> released). Current state lives in `docs/m8-projects.md`,
> `docs/m9-transcript-composer.md`, `docs/packaging-status.md`,
> and `docs/release-checklist.md`. Still genuinely open from
> this audit: parity re-capture vs v0.3.2 (needs a running
> host) and painted ADR 0001 perf proof; not release-ready
> without a verified Windows exe and signed APK.

Baseline: koko-v2 HEAD `5b745c6` (2026-12-10, PR #4 M4 composer merged).
Reference: koko main HEAD `b482d8f` (2026-12-18, PR #1131, v0.3.2).
Method: `CHANGELOG.md` releases 0.1.9–0.3.2 (2026-12-10 → 12-18),
`crates/koko-protocol/src/methods.rs`, GPUIX `apps/gpuix/src/` surface
tree, and v2 `docs/milestones.md`, `parity/*/LOG.md`, `docs/perf-m*.md`.
No feature below is inferred; each row cites a release/PR.

## What main added since the v2 baseline, grouped

### Requests, approvals, questions, safety
- Approval cards name concrete paths/commands, secrets masked (0.1.9, #162);
  concurrent answers settle once, credential detail redacted (0.2.9, #959).
- Plan turns ask once for read-only inspection (0.2.10, #974); approving a
  plan in-turn lets the same turn implement it (0.2.7, #820).
- Plan/Debug interaction modes orthogonal to permission mode (0.2.5, #622).
- Cancel pending mid-turn permission changes (0.3.1, #1095); confirm
  catastrophic recursive deletes even in Full access (#1109); computer-use
  consent card ignores answers for its first 750 ms (#1108).
- Single-choice question can carry an option plus a note (0.2.9, #934);
  expired questions restore typed answers into the composer (0.1.12, #369);
  mobile pending questions open as a half-sheet (0.2.6, #762).
- Schedule proposals reviewed/edited in chat, run only after approval
  (0.2.5 #698, 0.2.7 #847); approval timeout vs ended causes distinct (#704).

### Composer and transcript catch-up (M3/M4 surfaces moved)
- Compact composer layouts + legacy style, Attached/Flat outlines
  (0.3.0 #1067, 0.3.2 #1123); pasted text/images/files as inline chips (#1019).
- Queue: pause on stop/failure/limit (#1016), merge adjacent (#542),
  reorder (#364); steer reports what it actually did (0.2.9, #927) and a
  steer naming an ended turn is refused (#814).
- Image viewer zooms across the whole window, opens every image whole
  (0.3.2, #1128); inline visual expands to full screen (#1129); diagram
  zoom 50–300% with separate full-screen zoom (0.3.0, #1029).
- Math/Mermaid/SVG render without a web view; inline Markdown images,
  wiki links, bare-path links (0.2.0 #485, 0.2.10 #984/#994/#1012).
- Fork from a turn, pin messages, cached recap, export ZIP, selection
  actions, share message as image (0.1.11–0.1.12, #365/#368/#372/#373/#399/#400).
- Edit earlier prompt with keep-changes choice, regenerate last reply
  (0.1.10, #321); UltraCode toggle independent of effort (0.2.2, #490);
  safeguard model switches shown and selection restored (0.3.1, #1090).

### Sidebar, projects, organization
- Projects/Activity sidebar views, settle/reopen, per-thread dock and
  Thread details card, side chats (0.2.0, #453/#466); side chats start
  read-only with promote (0.2.5, #631).
- Multi-folder projects end to end: add folders anywhere, enforced access,
  files/search/terminals/new chats reach them, per-folder worktrees and
  Git scoping (0.3.0, #1011/#1027/#1032/#1035/#1038).
- Thread tags, snooze with Undo, archive finished children with parent,
  hide empty projects, stable running order (0.2.4 #586, 0.2.5 #630/#662,
  0.2.7 #806/#810); palette Active/Archived/All tabs (0.2.3, #512).
- Full thread-history search with dates and paging (0.2.5, #703);
  commit-history branch graph with search (0.3.0, #1018).

### Dock: files, changes, terminal, preview, pulls
- Diff line comments queued to composer, per-file stage/discard/stash,
  word-level toggle, spreadsheet cell copy (0.2.4 #616/#617, 0.3.0 #1015/#1028).
- Editor: autosave, file-tab save states, legacy-encoding decode/preserve,
  Markdown outline and front-matter properties (0.1.11 #360, 0.2.10
  #1006/#1008, 0.2.4 #603, 0.1.10 front matter).
- Terminal: searchable command history, shell override, finish/fail
  notifications, explain/fix selection, suggested command inserts without
  running (0.1.10 #184/#327, 0.2.4 #613/#618, 0.2.10 #995).
- PR card: merge method choice, approve from header, merge queue position,
  sort linked PRs (0.2.3 #503/#515/#524, 0.2.7 #805).
- Preview zoom/appearance/find/clear site data; browser interaction
  recording (0.2.3 #509, 0.1.10 #350).

### Settings, accounts, usage, privacy, icons
- Settings search lands on the exact control; customized marker +
  restore-default; message-column width with live preview; shortcut
  recorder and find-by-chord; reset to fresh install; settings recovery
  (0.2.8 #886/#893/#894, 0.2.9 #932, 0.2.3 #547, 0.2.5 #621).
- Rail usage card redesigned around what is left (0.3.2, #1126); usage
  compares cost/tokens/turns by provider, quota forecast, patterns
  (0.2.0 #448, 0.1.12 #401/#407); limits pooled across machines (#329).
- Privacy masking while sharing or recording (0.3.2, #1130).
- Pickable animated icon sets (Anime/Kawaii/Kubai/Current) and
  downloadable icon packs, six predownloaded, on desktop and mobile
  (0.3.1, #1087/#1091/#1100/#1101; packaged-artwork fix 0.3.2 #1124).

### Machines, network, schedules, notes/tasks, MCP
- MCP gateway: set up once, scope to threads, browser servers once per
  thread (0.2.5 #674, 0.3.1 #1106). Credential lending stopped (0.1.10, #188).
- Schedules: create/edit/delete from phone, starter templates, late-run
  wording, auto-pause after permission blocks, cross-machine list
  (0.2.7 #811, 0.2.5 #665/#692, 0.2.4 #580).
- Light background sync for other computers; machines panel last-good
  state; relay member token on identity check (0.2.7 #824, 0.2.10 #971,
  0.3.1 #1088).
- Notes/tasks pinned galleries and owning-machine routing (0.2.4 #565,
  0.1.10 #247).

### Mobile, updates, crash
- Mobile: reorderable bottom bar, two-pane split, schedules CRUD, account
  menu identity, limit card, home overview/inbox shelves, full-screen
  visuals (0.2.7 #807/#823, 0.2.8 #891/#895, 0.2.3 #508, 0.3.2).
- Updates: drain daemon before install, preserve running tasks across
  verified updates, suppress stale crash dialogs, What's new + release
  history (0.3.0 #1025, 0.3.2 #1127, 0.1.12 #374).
- Crash file with redacted report offer on next start (0.2.3, #545).

## Protocol drift risk (historical, superseded — see status note)

Main `methods.rs` now lists 174 method strings. v2 code references only
the M1–M4 subset (daemon.info, events.*, threads.* core, queue.*,
providers.list, skills.list, settings.get/update, approvals.respond,
projects.list/add, machines.info, network.status, git.branches,
files.search). Surfaces above need, at minimum: `approvals.list`,
`requests.act`, `threads.answer`, `threads.fork`, `threads.export`,
`threads.regenerate`, `threads.find`, `queue.merge/move/resume`,
`usage.limits/summary`, `schedules.*`, `notes.*`, `tasks.*`,
`terminals.*`, `git.status/stage/unstage/discard/commit/push/log`,
`files.list/read/write/send`, `previews.*`, `ports.*`, `spaces.*`,
`projects.update/remove/map/provision`, `outbox.*`, `accounts.offers`,
`picker.refusals`, `diagnostics.*`, `daemon.drain/activity`.
Treat every new method as a stop-and-ask protocol gate per milestone,
and re-verify event payload shapes (thread.updated, requests.progress,
notes.changed, spaces.changed, projects.changed) against main before
coding a surface — payload drift is the silent failure mode.

## Stale roadmap status (historical, superseded — see status note)

- README says "Milestone 1 in progress" and "review before the next
  begins" — both wrong: M3 done, M4 complete 2026-12-10 (parity
  94.4–97.4%, driver 20/20), and milestones run back-to-back per the
  owner's 2026-12-09 direction in `docs/milestones.md`.
- M5 as written ("requests/approvals, settings, remaining surfaces")
  now covers roughly six surfaces that each grew in main; M6 mobile
  likewise. Both are split below.
- Reference captures are kokod 0.1.6-era (composer LOG); parity must be
  re-captured against v0.3.2 before claiming 1:1 on any touched surface.
- Performance gates still unproven: ADR 0001 budgets (zero dropped
  frames scrolling a 1,000-message transcript; effectively zero idle
  CPU) have no M3/M4 measurement at that scale — perf-m4 covers typing
  instances and idle-after-typing only. Main also got faster meanwhile
  (0.2.10 #1010/#1013/#1014, 0.3.1 #1079), so the bar moved.

## Proposed sequence (M5 onward, historical — largely landed)

Each milestone: parity re-capture vs current main (both themes),
driver tests, perf numbers vs ADR 0001 budgets, known-gaps list.
Stop-and-ask gates unchanged: new dependency, protocol change,
1:1 deviation, framework workaround that changes behavior.

- **M5 — Protocol re-baseline + requests/approvals/questions.**
  First slice: approvals.list + requests.act + threads.answer wired
  through koko-protocol/client/core with fake-daemon tests, then the
  approval/question cards (concrete paths/commands, masked secrets,
  plan approval, permission-change cancel, catastrophic-delete
  confirm, computer-consent delay). Acceptance: cards settle once
  under concurrent answers; timeout vs decline distinct.
- **M6 — Settings, accounts, usage, privacy, icons.** Settings search
  to exact control, customized/restore-default, column width, shortcut
  recorder; usage/limits card; privacy masking toggle; icon set
  picker + downloadable packs. Acceptance: settings round-trip vs
  daemon rejection recovery; masking covers share/record surfaces.
- **M7 — Dock: files/editor, changes/Git, terminal, preview, pulls.**
  Acceptance: diff stage/discard/stash per file, terminal history,
  PR merge-method/queue; virtualized edited-files card perf check.
- **M8 — Projects, sidebar refresh, schedules, notes/tasks, search.**
  Multi-folder projects, Projects/Activity views, settle/snooze/tags,
  schedules CRUD, palette + history search. Acceptance: per-folder
  worktree/Git scoping matches main; search paging correct.
- **M9 — Transcript/composer catch-up.** Compact layouts + chips,
  queue pause/merge/reorder, steer reporting, image viewer, visual
  full screen, fork/pin/recap/export/share, UltraCode toggle.
  Acceptance: re-captured parity ≥ M4 band on touched states;
  1,000-message scroll perf gate measured here at the latest.
- **M10 — Mobile layouts + machines/network + updates/crash.**
  Bottom bar, two-pane, mobile schedules/limit card, pairing,
  update drain/preserve-tasks, crash report offer, What's new.
- **M11 — Release parity + performance hardening.** Full-surface
  parity sweep vs then-current main, ADR 0001 budgets proven
  (scroll, idle CPU, startup, memory), benchmark gates in CI.

## Next implementation slice (historical, done)

M5 slice 1: protocol re-baseline for requests only —
`approvals.list`, `requests.act`, `threads.answer` types + codecs in
`koko-protocol`, transport wiring in the Exact data crate per ADR 0003,
fake-daemon driver test for approve/decline/question-answer, no UI yet.
Stop-and-ask before adding any dependency the codecs need.
