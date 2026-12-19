# Exact fork plan (efrizalde/exact, branch koko-windows-host)

Grope forked expo/exact like zed/gpui for main koko. Goal: Koko MVP on Windows.
Pin base 23ac7cd. Windows preview refusals live in host/windows/src/lib.rs
Program::admit + form/src/admit.rs FormPlan::admit.

## Gaps, smallest first
1. Refusal -> degradation (LANDED slice 1): EXACT_WINDOWS_DEGRADE=1 warns
   instead of refusing Image/Svg/TextInput nodes, fetches, app sources,
   modules, commands, link targets, missing format-7 constructs. Plan opens;
   unsupported parts inert/empty. Effort: hours. Risk: engine may fault on
   missing data at runtime — verify on device.
2. Images (next): Linux host has media pipeline (host/linux desktop/raster.rs,
   exact-image-api, Host::pictures_with/size_images). Windows painter is
   shared CPU painter (display crate = exact-linux). Need: decode data:/asset
   (png/jpeg/svg), cache, blit in painter, image_sizes callback. Effort:
   days. SVG icons (data:image/svg+xml) first — Koko icon packs.
3. HTTP/source carrier: SLICE LANDED on fork
   (host/windows/src/carrier.rs + module worker thread).
   Answer::Later executes: daemon HTTP (ureq, Linux agent shape),
   storage payload files under %LOCALAPPDATA%\exact-windows\<app-id>
   (EXACT_WINDOWS_DATA_DIR overrides), one two-way WebSocket stream
   (tungstenite) whose frames fold into the module after the first
   value commits; reconnect backoff + 45s socket idle are host-owned
   (deadlines cannot cross the module seam; koko-data no longer sets
   them). Resource targets thread from the plan so the socket binds
   to its owning resource; mutation calls send on it. Async answers
   wake the window loop (tick settles the mailbox). Still refused by
   name: non-socket streams, surface/native/auth, continuations,
   listeners; declared plan fetches (LINKS fetches/data still None).
   Daemon-event topic announce refreshes live (fork 59458e6a98):
   announced topics cross the logic ABI in the call reply, the
   Windows host maps them to the sources watching the topic, and
   settle re-asks those resources with no input turn (proven by
   module test a_socket_frame_announce_refreshes_watching_resources_live
   on windows-latest). koko-logic therefore builds against the fork
   rev; a module built at the upstream pin announces nothing and
   rows update on interaction turns only. Attachment upload
   body_from cannot cross the seam.
4. Native module (rust.module koko-logic): SLICE LANDED on fork
   (host/windows/src/module.rs). EXACT_WINDOWS_MODULE=<dll> loads the
   logic cdylib via LoadLibrary/GetProcAddress, checks exact_logic_abi,
   runs metadata/bind/activate, answers app-source calls through
   logic/abi call_request/call_reply. `exact-windows --check-module
   <dll> <plan>` verifies headlessly. Staged host work executes via
   slice 3; resource targets thread from the plan (mutation index
   still unmapped: mutation calls carry target=None + Mutation
   socket turn).
5. Text fields in routed apps (after images): exact-windows-form apps already does native
   fields but FormPlan::admit refuses sources/resources/modules. 3+4 have
   landed, so next is relaxing form admission to routed-app admission.
   Effort: days.

## Order
1 degrade (open shell) -> 4 module -> 3 HTTP -> 2 images -> 5 fields.
1, 4, and 3 have landed, including live daemon-event refresh via the
announce transport (fork rev `59458e6a98`, which koko-data/koko-logic
now build against): staged daemon HTTP/WebSocket/storage work runs
(needs kokod or KOKO_URL+KOKO_TOKEN) and announced topics re-ask
watching resources with no input turn. Inputs/images are still inert,
so it is not usable yet and the Windows preview is untested by Grope
on a real Windows machine. Images (next), then fields, remain. Retest
upstream pin monthly; keep fork diff minimal for rebase.
