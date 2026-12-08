# Screenshot parity

One directory per surface. Each contains a `LOG.md` with:

- reference screenshots (current Koko app) per state, with window size,
  theme, and capture date;
- new-app screenshots of the same states at identical window sizes,
  captured with the framework's agent driver;
- diffs found, diffs fixed, and diffs accepted with reasons (intentional
  platform-material differences only).

Only final accepted screenshot pairs are committed (compressed).
Iteration intermediates live in `intermediates/` (gitignored).
