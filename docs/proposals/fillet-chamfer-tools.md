# Proposal: native fillet and chamfer tools

**Status:** design proposal; implementation not included  
**Scope:** solid B-rep edge operations

## User workflow

Both tools use the same interaction pattern:

1. Activate **Fillet** or **Chamfer** from the modeling tool rail/menu.
2. Click an edge to select it. Shift-click adds or removes edges; connected edge chains are accepted.
3. Type a dimension in the Value Control Box (VCB). Fillet uses a radius; chamfer uses a bevel distance. The normal unit parsing rules apply.
4. Show a preview of the proposed geometry while the value or edge selection changes.
5. Enter or click Apply to commit. Esc cancels without changing the model.

A committed operation is one transactional kernel op and one undo step. A refused operation must leave the model unchanged and explain why in the status line.

## Geometry and scope

- **Fillet:** create a tangent, constant-radius rounded transition between the two faces meeting at each selected edge.
- **Chamfer:** create a planar bevel between the two faces meeting at each selected edge, using the entered equal setback distance on both faces.
- Support a single edge and compatible connected edge chains. The first implementation may refuse chains or corner configurations that cannot be solved robustly; it must never silently produce partial or invalid geometry.
- Operate on real solid B-rep topology. Softening/smoothing edge flags and display-only mesh changes are not substitutes.
- Preserve a watertight, manifold solid and run the existing model validator before commit.
- Reject boundary/non-manifold edges, non-positive or non-finite dimensions, dimensions that consume adjacent faces, self-intersections, and unsupported vertex/corner configurations with actionable errors.
- Do not change the .shz format or model hashing merely to represent the result: the result should be ordinary B-rep faces and edges.

## Preview and transaction model

The preview must use the same geometric solver and validation rules as commit, without mutating the document. It should be invalidated when the selected edge set, dimension, model revision, or editing context changes. A failed preview is shown as a refusal, not as an approximate shape that can still be committed.

The committed operation must pass through the existing clone/mutate/validate/commit path and be replayable from its serialized Op representation. Undo and redo must reproduce the exact same topology.

## Implementation plan

1. Add kernel operation types and a geometry solver for edge offset/intersection and transition-surface construction.
2. Add kernel tests for convex and concave edges, orthogonal and oblique face pairs, edge chains, corners, near-limit dimensions, invalid geometry, deterministic replay, undo/redo, and watertightness.
3. Expose preview and commit through the wasm API using the existing worker/document interfaces.
4. Add edge-selection and dimension-entry tools in the front end, including VCB parsing, live preview, cancellation, status messages, and one-step commit.
5. Document the tools and limitations in the user guide; add an Unreleased changelog entry and an ADR describing the geometric and topology decisions.

## Acceptance criteria

- A user can select a box edge, enter a radius, preview and commit a rounded edge.
- A user can select a box edge, enter a distance, preview and commit a planar bevel.
- Compatible multi-edge selections work as one operation; unsupported combinations fail atomically with a useful message.
- Resulting solids remain watertight and pass the kernel validator.
- The operations serialize, replay, undo and redo deterministically.
- The UI preview and committed result use the same solver and agree geometrically.

## Repository process note

The contribution guide asks for an issue before larger features. GitHub Issues are disabled for this repository, so this proposal is submitted as a draft pull request for maintainer review instead. This is an RFC only; no functional implementation or test results are claimed.
