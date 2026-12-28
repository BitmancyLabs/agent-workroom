import { useEffect, useRef, useState } from "react";
import { api } from "../../lib/api";
import { toast } from "../../lib/toast";
import type { WorkflowView } from "../../lib/workflows";
import type { Edge, Step } from "../../lib/workflowText";
import { GAP_X, GAP_Y, placeMissing, type Positions } from "./layout";

const enc = encodeURIComponent;

// Where the workflow graph's boxes are: read once from the server, saved a moment after a drag, and choosing a place
// for a new step.
export function usePositions(org: string, id: string, v: WorkflowView | undefined) {
  const [positions, setPositions] = useState<Positions>({});

  // Where the person put the boxes, read once; afterwards the page's own copy is what is drawn and saved.
  const placedOnce = useRef(false);
  useEffect(() => {
    if (v && !placedOnce.current) { placedOnce.current = true; setPositions(v.layout?.positions ?? {}); }
  }, [v]);

  // Box positions are saved a moment after a drag ends; they change nothing but the drawing.
  const layoutTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const saveLayout = (p: Positions) => api("POST", `/api/orgs/${enc(org)}/workflows/${enc(id)}/layout`, { positions: p });
  const moved = (p: Positions) => {
    setPositions(p);
    clearTimeout(layoutTimer.current);
    layoutTimer.current = setTimeout(() => {
      saveLayout(p).catch((e: Error) => toast(`Where the boxes are was not saved: ${e.message}`, true));
    }, 400);
  };

  const placeNew = (sid: string, steps: Step[], edges: Edge[], start: string, sel: string | null) => {
    // Under the step that is picked, or beside the others; never on top of a box.
    const placed = placeMissing(steps, edges, start, positions);
    const all = Object.values(placed);
    const at = sel && placed[sel] ? { x: placed[sel].x, y: placed[sel].y + GAP_Y } : { x: all.length ? Math.max(...all.map((p) => p.x)) + GAP_X : 0, y: 0 };
    while (all.some((p) => Math.abs(p.x - at.x) < GAP_X * 0.8 && Math.abs(p.y - at.y) < GAP_Y * 0.6)) at.x += GAP_X;
    setPositions({ ...placed, [sid]: at });
  };

  const renameStep = (from: string, to: string) => {
    if (positions[from]) { const { [from]: at, ...rest } = positions; setPositions({ ...rest, [to]: at }); }
  };

  return { positions, moved, saveLayout, placeNew, renameStep };
}
