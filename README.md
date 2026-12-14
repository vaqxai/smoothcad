# SmoothCAD — k-smooth architectural CAD (PoC)

A 2D/3D architectural CAD proof of concept (Rust + egui/eframe, runs as a WASM single-page app)
built on the multiplicative k-smooth arithmetic from *"System zapisu multiplikatywnego i arytmetyka
liczb k-gładkich"* and `project_unit_space_interactive.py`.

Every coordinate, length, area and proportion is an **exponent vector over the prime base B_k**
(a k-smooth rational in project units **U**). Floats are used only to paint pixels; metres and
millimetres exist only at the input/output boundary.

## Run

```sh
trunk serve --release        # web: http://127.0.0.1:8080
cargo run --release          # native desktop window
cargo test --release         # engine tests (reproduce the paper's statistics)
trunk build --release        # static site in dist/
```

## Paper → code map

| Paper | Where |
|---|---|
| §1 vector representation, Φ_k | `smooth::Dim` (`num_den`, `to_q`) |
| §2 group (D_k,·) ≅ (Z^n,+) | `Dim::mul` / `Dim::div` — always exact, never touches the engine |
| §3 generalised GCD + S-unit table O(1) | `gen_gcd`, `SUnitTable` (core B_7, built once at start-up) |
| §4 Fermat/Euler congruence sieve, v_q(z'), canonical embedding ι | `Space::combine`, `eval_mod`, `Doc::embed_all` |
| §4 metric d(x,y)=\|x−y\| | `combine(.., sub = true)` — wall lengths, room sizes, offsets |
| §6.3 LCM projection M → integer grid | `lcm_projection`, *Export integer grid (×M)* |
| §7.2 penalty budget, k_cap, early exit | `Space::k_cap`, `penalty_for`, residual check in `combine` |
| §7.3 Proportional Snap (continued fractions) | `Space::snap_value` — plot depth, catalogue doors/windows |
| §7.3 Proportional Snap (vector neighbourhood) | `Space::snap_combine` — rejected additions |
| §7.3 dynamic multiplicative snap grid | `Space::snap_cursor`, `grid_nodes` — cursor ticks in the plan |
| §8 local project unit 1 U = L/(T·P), secondary units | `ProjectUnit`, `default_secondary_units`, calculator `u`/`nowa` |
| §8 output Ψ with ε_mm | `ProjectUnit::to_mm`, construction schedule, DXF |
| extension: diagonals as surds L² ∈ D_k | `smooth::Surd`, `smooth_slopes`, `Doc::add_wall_diag` |
| extension: angular grid, π symbolic | `Doc::add_curve` (circles, ovals, arcs) |
| extension: Størmer pairs for stairs | `smooth::stormer`, `Doc::stair_plan` |
| extension: storeys, roofs (rise = pitch·run, rafter surd) | `Doc::add_level`, `Doc::add_roof` |

Tests check the paper's numbers: 17 S-unit solutions for {2,3,5}; 38 pairs with a 7-smooth sum;
2072 coprime 5-smooth pairs ≤ 100 000, of which 459 are 97-smooth and 762 have a prime sum.
(For {2,3,5,7} the table has 63 solutions, the literature value; the paper says 64.)

## Using it

Tools (keys): **S**elect · **W**all (orthogonal or diagonal, chained) · **R**oom · **C**olumn ·
**O**pening (catalogue) · **D**ivide span into n (odd divisions) · **G**uide · **M**easure ·
**A**rc · c**I**rcle · o**V**al · s**T**air · roo**F** (flat, shed, gable, hip/pyramid, dome).
Storeys are listed in the left panel: pick the active one, add one on top, or hide upper storeys
in 3D to look inside.
Plan: wheel = zoom, right/middle drag = pan, Esc = cancel, Del = delete, Ctrl+Z/Y.
3D: drag = orbit, right drag = pan, wheel = zoom.

The engine trace panel shows every additive operation: GCD reduction → table hit or congruence
sieve → base expansion / early exit → snap. The calculator is a port of the Python REPL
(`/ n`, `* n`, `+ n`, `- n`, `u <unit> [n]`, `nowa <name> <U>`, `set <U>`, `reset`).

## Deliberate interpretations

* Proportional Snap is a projection onto the **current** D_k: it never spends penalty budget.
  Operations themselves (e.g. a division point needing 13) may expand the base within budget.
* The paper's neighbourhood N(e_y) = e_y ± u_i is searched to radius 2 (which contains the ratio
  moves y·p_i/p_j) and merged with the nearest nodes of the multiplicative grid (den ≤ 12); the
  closest passing candidate wins.
* Fit checks (does an opening fit in a wall?) are comparisons, not stored dimensions, so they
  are evaluated exactly in Q without requiring closure in D_k.
* Diagonal lengths are irrational, so they are outside every D_k. A wall may only run along a
  *smooth slope* q:p, where p, q and p²+q² are all k-smooth (1:1, 2:1, 3:1, 4:3, 7:1, 24:7 …).
  Its ends are a ± (d·q, d·p), two engine additions. Its length is stored exactly as
  L² = d²·(p²+q²), which is a group operation, so L itself has half-integer exponents. For
  Pythagorean slopes such as 4:3 and 24:7, L lies in D_k (for example, 3:4:5).
* Circles, ovals and arcs: the centre is a grid point and the radii are nodes of the
  multiplicative grid. Angles are fractions of a turn, n/d with n and d k-smooth (1/8, 1/6, 1/5,
  1/7 …). The sweep a1 − a0 goes through the engine. Lengths and areas are exact multiples of π
  (group operations), and π enters only at Ψ.
* Stairs use n risers where n and n−1 are both k-smooth (a Størmer pair; there are finitely many
  for each k). That makes riser = H·n⁻¹ and run = going·(n−1) pure group operations. n is the pair
  closest to a 175 mm riser, and the going is snapped from Blondel's 2r + g = 630 mm.
* Storey elevations are engine additions (elevation + height). For roofs, rise = pitch·run is a
  group operation. The rafter run·√(1+pitch²) needs one addition, 1 + pitch², and is exact for
  Pythagorean pitches (3/4 gives 5/4). A roof is stored by its centre and half-extents, so the
  roof tool snaps the far corner until the centre is also exact.
