# GPU AMaZE lazy zeroing, pass 3 block-walking, pass fusion, and pipelining

GPU AMaZE demosaicing (`greycard-gpu/src/amaze.rs`, `amaze.wgsl`)
previously zeroed all 27 scratch planes up front in `init` (~17 GB of
writes at 102 MP), ran pass 3 (`choose`) one cell per memory stall with
160-thread workgroups, dispatched 19 separate passes, uploaded the
entire mosaic before submitting batch 0, and waited for each batch
before submitting the next.

## What changed

- **Lazy scratch plane zeroing (`init`, `clear`).** Because no pass
  reads a plane before its first writer, each first-writer pass zeroes
  only the cells it skips, eliminating ~17 GB of upfront writes on a
  102 MP frame.
- **Pass 3 block-walk (`choose`, `walk`, `walk_blocks`).** Generates an
  unrolled 8-cell block loop in `walk` that preloads lookahead samples
  up front, evaluates the recurrence in registers, and writes all 8
  results together with 16 walkers per workgroup (cutting `choose` from
  ~0.16 s to ~0.06 s on 102 MP). `variance` keeps the reference's plain
  products, with `pinned` barriers, so its rounding and tie-breaks over
  smooth regions follow the reference.
- **Pass fusion and plane reduction (19 -> 16 passes, 27 -> 24 planes).**
  - Folds `disagreement` and `nyquist_test` into `weights` (`cddiffsq`),
    dropping `CDDIFFSQ` (~0.114 s -> ~0.070 s).
  - Folds the `border` ring pass into `output` (`ring_at`), removing
    `Shape::Band`.
  - Has `init` write only `CFA` (`curvature` and `output` read green
    sites directly from `CFA`).
  - Recomputes red/blue diagonal gradients (`delp`, `delm`) inline in
    `chroma_diagonal` with order-pinned sums (`diagonal_wt`, `across`),
    dropping `DELP`/`DELM` (~0.090 s -> ~0.071 s).
  - Keeps remaining planes in their original storage bindings
    (`HELD = [7, 7, 5, 5]`, plane-major layout) so load/store scheduling
    and rounding stay as they were.
- **Pipelined mosaic uploads, 2-batch queue, and parallel staging copy.**
  Uploads mosaic rows incrementally ahead of the first batch that reads
  them (through `Context::upload_mosaic_rows`, the CA correction's
  upload taking a row range), keeps two batches in flight via
  `Context::wait_for` with a bounded fallback poll, and copies mapped staging buffers in parallel using
  `demosaic::copy_back`.

## Verification

- `cargo fmt --check`, `cargo clippy -p greycard-gpu --all-targets -- -D warnings`.
- Unit tests Naga-validate the expanded WGSL, assert `//#walk_blocks`
  expansion, verify `HELD = [7, 7, 5, 5]` bounds, and assert `s0`/`s1`
  binding assignments (`CFA`, `GREEN`, `VCD`, `HCD`, `VCDALT`, `HCDALT`).
- Integration tests in `tests/amaze.rs` (including minimal 1-pixel
  partial tiles `(129, 129)`) and `tests/demosaic.rs` (AMaZE dual) pass.
- No explicit `fma` anywhere: each backend fuses or not as it did for
  the previous kernels' code. The lazy zeroing and the pipelining are
  bit-identical to the step before them. On Metal, whose compiler fuses
  multiply-adds, the pass 3 and fused-pass output differs from the
  previous kernels' by float rounding and lands slightly closer to the
  CPU reference: over a 102 MP frame's interior the largest error
  against it is 5.6e-3, against 7.1e-3 before.
- On M1 Pro at 102 MP (with readback), AMaZE drops from ~0.79 s to
  ~0.58 s (before pass 3/fusion/diagonal wins cut another ~0.16 s+ off
  kernel time) and AMaZE dual from ~1.76 s to ~0.77 s–0.82 s.
