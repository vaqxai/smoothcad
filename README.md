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

Tests check the paper's numbers: 17 S-unit solutions for {2,3,5}; 38 pairs with a 7-smooth sum;
2072 coprime 5-smooth pairs ≤ 100 000, of which 459 are 97-smooth and 762 have a prime sum.
(For {2,3,5,7} the table has 63 solutions, the literature value; the paper says 64.)

## Using it

Tools (keys): **S**elect · **W**all (orthogonal, chained) · **R**oom · **C**olumn · **O**pening
(catalogue) · **D**ivide span into n (odd divisions) · **G**uide · **M**easure.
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
* Walls are orthogonal: diagonal lengths are irrational and outside every D_k.
