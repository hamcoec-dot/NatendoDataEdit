/** The moving dotted outline ("marching ants") round what Copy or Cut marked.
 *  Pure geometry and timing; Grid.svelte paints it on its own thin canvas over
 *  the grid, so a step of the animation never redraws the grid itself. */

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Time between two steps of the outline (about Excel's pace). */
export const ANTS_MS = 80;
/** Dash and gap length, in pixels. */
export const ANTS_DASH = 4;
/** How far past the cell area an open side is pushed, so the clip hides it. */
const OUT = 4;

/** The next dash offset: one pixel along, round the dash and gap. */
export function nextStep(step: number): number {
  return (step + 1) % (ANTS_DASH * 2);
}

/** The outline's stroke rectangle (a 2 px line on it), or null when the block
 *  is nowhere in the cell area `clip`.
 *
 *  Each side is drawn 1 px outside the block's cell edge, so the outline sits
 *  on the grid line and stands apart from the selection frame drawn inside the
 *  cells. A side that meets the cell area's edge is drawn just inside it.
 *  A side of a block that runs on past the view (`openLeft`/`openTop` from the
 *  caller for a block scrolled away; right and bottom from the box itself) is
 *  pushed out of the clip, so that side stays open, as in Excel. */
export function antsRect(b: Box, clip: Box, openLeft: boolean, openTop: boolean): Box | null {
  const cr = clip.x + clip.w;
  const cb = clip.y + clip.h;
  if (b.w <= 0 || b.h <= 0 || clip.w <= 0 || clip.h <= 0) return null;
  if (b.x >= cr || b.y >= cb || b.x + b.w <= clip.x || b.y + b.h <= clip.y) return null;
  const left = openLeft ? clip.x - OUT : Math.max(b.x - 1, clip.x + 1);
  const top = openTop ? clip.y - OUT : Math.max(b.y - 1, clip.y + 1);
  const right = b.x + b.w > cr ? cr + OUT : Math.min(b.x + b.w + 1, cr - 1);
  const bottom = b.y + b.h > cb ? cb + OUT : Math.min(b.y + b.h + 1, cb - 1);
  if (right <= left || bottom <= top) return null;
  return { x: left, y: top, w: right - left, h: bottom - top };
}
