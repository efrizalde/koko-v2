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
2. Images: Linux host has media pipeline (host/linux desktop/raster.rs,
   exact-image-api, Host::pictures_with/size_images). Windows painter is
   shared CPU painter (display crate = exact-linux). Need: decode data:/asset
   (png/jpeg/svg), cache, blit in painter, image_sizes callback. Effort:
   days. SVG icons (data:image/svg+xml) first — Koko icon packs.
3. HTTP/source carrier: Linux has http_agent + fetches link; windows LINKS
   fetches:None, data:None. Wire fetches link to a reqwest/ureq-style agent
   thread + mailbox like linux Host. Effort: days.
4. Native module (rust.module koko-logic): SLICE LANDED on fork
   (host/windows/src/module.rs). EXACT_WINDOWS_MODULE=<dll> loads the
   logic cdylib via LoadLibrary/GetProcAddress, checks exact_logic_abi,
   runs metadata/bind/activate, answers app-source calls through
   logic/abi call_request/call_reply. `exact-windows --check-module
   <dll> <plan>` verifies headlessly. Remaining: answers staging host
   work (Answer::Later: HTTP/socket/storage) refused by name until
   slice 3 carrier executes them and delivers parse outcomes; resource/
   mutation targets not yet threaded (calls use target=None).
5. Text fields in routed apps: exact-windows-form apps already does native
   fields but FormPlan::admit refuses sources/resources/modules. After 3+4,
   relax form admission to routed-app admission. Effort: days.

## Order
1 degrade (open shell) -> 4 module -> 3 HTTP -> 2 images -> 5 fields.
Module+HTTP give working data; images/fields polish. Retest upstream pin
monthly; keep fork diff minimal for rebase.
