import type { EditResult } from "../kernel/client";
import type { Entity, V3 } from "../kernel/types";
import { parseVcb, notHere } from "../lib/vcb";
import { EMPTY_VIEW, Tool, markerOf, type ToolEvent, type ToolView } from "./tool";

const MIN_CHAMFER = 1e-5;

type EdgeEntity = Extract<Entity, { kind: "edge" }>;

/** A first UI path for the straight-edge chamfer kernel operation. */
export class ChamferTool extends Tool {
  readonly id = "chamfer" as const;
  private edge: EdgeEntity | null = null;
  private previewToken = 0;
  private previewDistance: number | null = null;

  valueLabel(): string {
    return "Distance";
  }

  activate(): void {
    this.edge = this.selectedEdge();
    this.host.showValue(this.host.fmt(0.00635)); // 1/4 inch
    this.host.status(this.edge
      ? "Chamfer: type a distance and press Enter, or click another solid edge."
      : "Chamfer: select one straight edge of a solid, then type a distance and press Enter.");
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
    return this.previewDistance !== null;
  }

  cancel(): boolean {
    if (!this.busy()) return false;
    this.clearPreview();
    this.host.changed();
    return true;
  }

  private clearPreview(): void {
    this.previewToken++;
    this.previewDistance = null;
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
      this.host.status("Chamfer edge selected. Type a distance and press Enter.");
      this.host.changed();
    } else if (picked) {
      this.host.status("Chamfer needs one straight edge belonging to a solid.", true);
    }
  }

  onValueInput(text: string): void {
    const h = this.host;
    const parsed = parseVcb(text, h.units());
    const edge = this.edge ?? this.selectedEdge();
    if (!parsed.ok || parsed.value.kind !== "length" || parsed.value.m < MIN_CHAMFER || !edge || edge.owner.kind !== "object") {
      this.clearPreview();
      return;
    }
    const distance = parsed.value.m;
    if (!h.chamferPreview || !h.setPreviewMesh) return;
    const token = ++this.previewToken;
    this.previewDistance = distance;
    void h.chamferPreview({ op: "chamfer_edge", object: edge.owner.id, a: edge.a as V3, b: edge.b as V3, distance }).then((result) => {
      if (token !== this.previewToken) return;
      if (typeof result === "string") {
        this.previewDistance = null;
        h.setPreviewMesh?.(null);
        h.status(result, true);
      } else {
        h.setPreviewMesh?.(result);
        h.status("Chamfer preview — press Enter to apply or Esc to cancel.");
      }
      h.changed();
    });
  }

  onValue(text: string): void {
    const h = this.host;
    const parsed = parseVcb(text, h.units());
    if (!parsed.ok) return void h.status(parsed.error, true);
    if (parsed.value.kind !== "length") return void h.status(notHere(parsed.value, "Chamfer", "a distance"), true);
    const distance = parsed.value.m;
    if (!(distance >= MIN_CHAMFER)) return void h.status("Chamfer distance must be greater than zero.", true);

    const edge = this.edge ?? this.selectedEdge();
    if (!edge || edge.owner.kind !== "object") {
      return void h.status("Select one edge of a solid before entering a chamfer distance.", true);
    }
    const before = h.selection();
    this.clearPreview();
    void h.apply(
      { op: "chamfer_edge", object: edge.owner.id, a: edge.a as V3, b: edge.b as V3, distance },
      (result: EditResult) => {
        const stats = result.scene.state.stats;
        return `Chamfered edge by ${h.fmt(distance)} ${h.unitLabel()}. ${stats.objects} solid(s): ${stats.faces} faces, ${stats.edges} edges, ${stats.vertices} vertices, ${stats.watertight ? "watertight" : "OPEN"}.`;
      },
    ).then((result) => {
      if (!result) return;
      h.setSelection([]);
      h.rememberSelection?.(before);
      this.edge = null;
      h.showValue(h.fmt(distance));
      h.changed();
    });
  }

  view(): ToolView {
    const marker = markerOf(null);
    return { ...EMPTY_VIEW, marker };
  }
}
