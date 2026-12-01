import type { EditResult } from "../kernel/client";
import type { Entity, V3 } from "../kernel/types";
import { parseVcb, notHere } from "../lib/vcb";
import { EMPTY_VIEW, Tool, markerOf, type ToolEvent, type ToolView } from "./tool";

const MIN_FILLET = 1e-5;

type EdgeEntity = Extract<Entity, { kind: "edge" }>;

/** A first UI path for the straight-edge fillet kernel operation. */
export class FilletTool extends Tool {
  readonly id = "fillet" as const;
  private edge: EdgeEntity | null = null;
  private previewToken = 0;
  private previewRadius: number | null = null;

  valueLabel(): string {
    return "Radius";
  }

  activate(): void {
    this.edge = this.selectedEdge();
    this.host.showValue(this.host.fmt(0.00635)); // 1/4 inch
    this.host.status(this.edge
      ? "Fillet: type a radius and press Enter, or click another solid edge."
      : "Fillet: select one straight edge of a solid, then type a radius and press Enter.");
  }

  deactivate(): void {
    this.edge = null;
    this.clearPreview();
    super.deactivate();
  }

  reset(): void {
    this.edge = null;
    this.clearPreview();
  }

  modelChanged(): void {
    this.edge = this.selectedEdge();
    this.clearPreview();
  }

  busy(): boolean {
    return this.previewRadius !== null;
  }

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

  private selectedEdge(): EdgeEntity | null {
    const selected = this.host.selection();
    if (selected.length !== 1) return null;
    const e = selected[0];
    return e.kind === "edge" && e.owner.kind === "object" ? e : null;
  }

  onEvent(e: ToolEvent): void {
    if (e.type !== "click") return;
    const picked = e.picked?.entity;
    if (picked?.kind === "edge" && picked.owner.kind === "object") {
      this.edge = picked;
      this.clearPreview();
      this.host.setSelection([picked]);
      this.host.status("Fillet edge selected. Type a radius and press Enter.");
      this.host.changed();
    } else if (picked) {
      this.host.status("Fillet needs one straight edge belonging to a solid.", true);
    }
  }

  onValueInput(text: string): void {
    const h = this.host;
    const parsed = parseVcb(text, h.units());
    const edge = this.edge ?? this.selectedEdge();
    if (!parsed.ok || parsed.value.kind !== "length" || parsed.value.m < MIN_FILLET || !edge || edge.owner.kind !== "object") {
      this.clearPreview();
      return;
    }
    const radius = parsed.value.m;
    if (!h.filletPreview || !h.setPreviewMesh) return;
    const token = ++this.previewToken;
    this.previewRadius = radius;
    void h.filletPreview({ op: "fillet_edge", object: edge.owner.id, a: edge.a as V3, b: edge.b as V3, radius }).then((result) => {
      if (token !== this.previewToken) return;
      if (typeof result === "string") {
        this.previewRadius = null;
        h.setPreviewMesh?.(null);
        h.status(result, true);
      } else {
        h.setPreviewMesh?.(result);
        h.status("Fillet preview — press Enter to apply or Esc to cancel.");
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

    const edge = this.edge ?? this.selectedEdge();
    if (!edge || edge.owner.kind !== "object") {
      return void h.status("Select one edge of a solid before entering a fillet radius.", true);
    }
    const before = h.selection();
    this.clearPreview();
    void h.apply(
      { op: "fillet_edge", object: edge.owner.id, a: edge.a as V3, b: edge.b as V3, radius },
      (result: EditResult) => {
        const stats = result.scene.state.stats;
        return `Filleted edge by ${h.fmt(radius)} ${h.unitLabel()}. ${stats.objects} solid(s): ${stats.faces} faces, ${stats.edges} edges, ${stats.vertices} vertices, ${stats.watertight ? "watertight" : "OPEN"}.`;
      },
    ).then((result) => {
      if (!result) return;
      h.setSelection([]);
      h.rememberSelection?.(before);
      this.edge = null;
      h.showValue(h.fmt(radius));
      h.changed();
    });
  }

  view(): ToolView {
    const marker = markerOf(null);
    return { ...EMPTY_VIEW, marker };
  }
}
