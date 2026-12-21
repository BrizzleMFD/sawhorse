import type { EditResult } from "../kernel/client";
import type { Entity, KernelOp, V3 } from "../kernel/types";
import { parseVcb, notHere } from "../lib/vcb";
import { EMPTY_VIEW, Tool, markerOf, type ToolEvent, type ToolView } from "./tool";

const MIN_FILLET = 1e-5;
type EdgeEntity = Extract<Entity, { kind: "edge" }>;

function sameEdge(a: EdgeEntity, b: EdgeEntity): boolean {
  if (a.owner.kind !== "object" || b.owner.kind !== "object" || a.owner.id !== b.owner.id) return false;
  const close = (p: V3, q: V3) => p.every((v, i) => Math.abs(v - q[i]) < 1e-8);
  return (close(a.a as V3, b.a as V3) && close(a.b as V3, b.b as V3)) ||
    (close(a.a as V3, b.b as V3) && close(a.b as V3, b.a as V3));
}

/** Multi-edge fillet: Shift-click adds/removes edges; all selected edges share one radius. */
export class FilletTool extends Tool {
  readonly id = "fillet" as const;
  private edges: EdgeEntity[] = [];
  private previewToken = 0;
  private previewRadius: number | null = null;
  private cornerStyle: "rolling_ball" | "sharp" = "rolling_ball";

  private cornerStyleLabel(): string {
    return this.cornerStyle === "rolling_ball" ? "Rolling Ball" : "Sharp";
  }

  private selectionHint(): string {
    return `Fillet: ${this.edges.length} edge(s) selected. Shift-click to add/remove; type a shared radius and press Enter. Corner style: ${this.cornerStyleLabel()} (V to switch).`;
  }

  valueLabel(): string { return "Radius"; }

  activate(): void {
    this.edges = this.selectedEdges();
    this.host.setSelection(this.edges);
    this.host.showValue(this.host.fmt(0.00635));
    this.host.status(this.edges.length
      ? this.selectionHint()
      : "Fillet: select a solid edge. Shift-click additional edges, type a radius, and press Enter. V switches Rolling Ball / Sharp corners.");
  }

  deactivate(): void { this.edges = []; this.clearPreview(); super.deactivate(); }
  reset(): void { this.edges = []; this.clearPreview(); }
  modelChanged(): void { this.edges = this.selectedEdges(); this.clearPreview(); }
  busy(): boolean { return this.previewRadius !== null; }

  cancel(): boolean {
    if (!this.busy()) return false;
    this.clearPreview();
    this.host.changed();
    return true;
  }

  private clearPreview(): void {
    this.previewToken++;
    this.previewRadius = null;
    this.host.setPreviewMesh?.(null);
  }

  private selectedEdges(): EdgeEntity[] {
    const selected = this.host.selection().filter((e): e is EdgeEntity =>
      e.kind === "edge" && e.owner.kind === "object");
    if (!selected.length) return [];
    const owner = selected[0].owner.id;
    return selected.filter(e => e.owner.id === owner);
  }

  private operation(radius: number): Extract<KernelOp, { op: "fillet_edge" | "fillet_edges" }> | null {
    if (!this.edges.length) return null;
    const object = this.edges[0].owner.id;
    if (this.edges.some(e => e.owner.kind !== "object" || e.owner.id !== object)) return null;
    if (this.edges.length === 1) {
      const e = this.edges[0];
      return { op: "fillet_edge", object, a: e.a as V3, b: e.b as V3, radius };
    }
    return {
      op: "fillet_edges",
      object,
      edges: this.edges.map(e => [e.a as V3, e.b as V3] as [V3, V3]),
      radius,
      corner_style: this.cornerStyle,
    };
  }

  onKey(e: KeyboardEvent): boolean {
    if (e.key.toLowerCase() !== "v" || e.ctrlKey || e.metaKey || e.altKey) return false;
    this.cornerStyle = this.cornerStyle === "rolling_ball" ? "sharp" : "rolling_ball";
    this.clearPreview();
    this.host.status(`Fillet corner style: ${this.cornerStyleLabel()}. ${this.edges.length} edge(s) selected.`);
    this.host.changed();
    return true;
  }

  onEvent(e: ToolEvent): void {
    if (e.type !== "click") return;
    const picked = e.picked?.entity;
    if (picked?.kind === "edge" && picked.owner.kind === "object") {
      const existing = this.edges.find(edge => sameEdge(edge, picked));
      if (!e.shift) {
        this.edges = [picked];
      } else if (this.edges.length && this.edges[0].owner.id !== picked.owner.id) {
        this.host.status("A fillet selection can only contain edges from one solid.", true);
        return;
      } else if (existing) {
        this.edges = this.edges.filter(edge => !sameEdge(edge, picked));
      } else {
        this.edges = [...this.edges, picked];
      }
      this.clearPreview();
      this.host.setSelection(this.edges);
      this.host.status(this.selectionHint());
      this.host.changed();
    } else if (picked) {
      this.host.status("Fillet needs straight edges belonging to the same solid.", true);
    }
  }

  onValueInput(text: string): void {
    const h = this.host;
    const parsed = parseVcb(text, h.units());
    if (!parsed.ok || parsed.value.kind !== "length" || parsed.value.m < MIN_FILLET) {
      this.clearPreview();
      return;
    }
    const radius = parsed.value.m;
    const op = this.operation(radius);
    if (!op) { this.clearPreview(); return; }
    if (!h.filletPreview || !h.setPreviewMesh) return;
    const token = ++this.previewToken;
    this.previewRadius = radius;
    void h.filletPreview(op).then(result => {
      if (token !== this.previewToken) return;
      if (typeof result === "string") {
        this.previewRadius = null;
        h.setPreviewMesh?.(null);
        h.status(result, true);
      } else {
        h.setPreviewMesh?.(result);
        h.status(`Fillet preview — ${this.edges.length} edge(s), ${this.cornerStyleLabel()} corners. Press Enter to apply or Esc to cancel.`);
      }
      h.changed();
    });
  }

  onValue(text: string): void {
    const h = this.host;
    const parsed = parseVcb(text, h.units());
    if (!parsed.ok) return void h.status(parsed.error, true);
    if (parsed.value.kind !== "length") return void h.status(notHere(parsed.value, "Fillet", "a radius"), true);
    const radius = parsed.value.m;
    if (!(radius >= MIN_FILLET)) return void h.status("Fillet radius must be greater than zero.", true);
    const op = this.operation(radius);
    if (!op) return void h.status("Select one or more edges belonging to the same solid.", true);

    const before = h.selection();
    const count = this.edges.length;
    const styleLabel = this.cornerStyleLabel();
    this.clearPreview();
    void h.apply(op, (result: EditResult) => {
      const stats = result.scene.state.stats;
      return `Filleted ${count} edge(s) by ${h.fmt(radius)} ${h.unitLabel()} (${styleLabel} corners). ${stats.objects} solid(s): ${stats.faces} faces, ${stats.edges} edges, ${stats.vertices} vertices, ${stats.watertight ? "watertight" : "OPEN"}.`;
    }).then(result => {
      if (!result) return;
      h.setSelection([]);
      h.rememberSelection?.(before);
      this.edges = [];
      h.showValue(h.fmt(radius));
      h.changed();
    });
  }

  view(): ToolView {
    return { ...EMPTY_VIEW, marker: markerOf(null) };
  }
}
