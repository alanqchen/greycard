# §1040. A variant Apple compiles wrong (2026-12-14)

**What showed it.** After the merge that brought in §904, the
viewport's gamut check failed on an M1 Pro. The shader's variant for a
look table, a camera profile's curve, and the gamut op together drew
3054 of 6144 bytes away from the full shader's, by up to 185 levels:
a saturated red came out near white. The full shader matched the CPU.
Clean upstream fails the same way, so the merge did not cause it.

**What it is.** §904 rewrote the gamut walk's turns with `select` so
FXC can compile it. Every form FXC accepts gave the same wrong bytes,
and only the old form, which writes the turns into an array at an
index known at run time, drew right. Keeping more parts in the variant
also made it right, though no one part did. A wrong picture that comes
and goes with how much code is around it points to Apple's compiler,
which wgpu runs with fast math on, and not to the shader's logic.

**What we do.** On Apple's GPUs, a draw that runs all three parts goes
through the full shader and never builds that variant
(`variants::miscompiled_on_apple`). The full shader is correct, so only
that kind of draw is a little slower. Reverting §904 was not an option:
it would bring back the crash at start on machines where Direct3D
falls back to FXC.

**What is not done.** We have not found the exact optimization at
fault, or a form that Apple and FXC both compile right. The check
covers what the tests draw, so another variant could be wrong in a way
no test reaches. The fallback can go once a form passes on both.

**Replaced by upstream's.** Upstream merged the same fallback as
PR 657 (issue 620), keyed on the Metal backend rather than on an
Apple build: `variants::sound`. The fork now uses it, and
`miscompiled_on_apple` is gone.
