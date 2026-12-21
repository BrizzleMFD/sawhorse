import { describe, expect, it } from "vitest";
import type { Entity } from "../kernel/types";
import { fakeHost } from "./fakeHost";
import { FilletTool } from "./fillet";

const tick = () => new Promise((resolve) => setTimeout(resolve, 0));
const edge = (a: [number, number, number], b: [number, number, number]): Entity => ({
  kind: "edge",
  owner: { kind: "object", id: 1 },
  a,
  b,
  drawn: false,
});

const twoEdges = [
  edge([0, 0, 0], [0, 0, 1]),
  edge([0, 0, 1], [1, 0, 1]),
];

describe("Fillet", () => {
  it("uses Rolling Ball corners by default for multiple selected edges", async () => {
    const h = fakeHost();
    h.sel = twoEdges;
    const tool = new FilletTool(h);
    tool.activate();

    tool.onValue("1/4");
    await tick();

    expect(h.ops.at(-1)).toMatchObject({
      op: "fillet_edges",
      radius: 0.00635,
      corner_style: "rolling_ball",
    });
    expect(h.statuses.at(-1)?.text).toContain("Rolling Ball corners");
  });

  it("switches to Sharp corners with V", async () => {
    const h = fakeHost();
    h.sel = twoEdges;
    const tool = new FilletTool(h);
    tool.activate();

    expect(tool.onKey({
      key: "v",
      ctrlKey: false,
      metaKey: false,
      altKey: false,
    } as KeyboardEvent)).toBe(true);

    tool.onValue("1/4");
    await tick();

    expect(h.ops.at(-1)).toMatchObject({
      op: "fillet_edges",
      corner_style: "sharp",
    });
    expect(h.statuses.at(-1)?.text).toContain("Sharp corners");
  });
});
