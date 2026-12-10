/** What "Delete hidden rows" will take: how many, and how many of them were hidden by hand. The title row always
 *  stays, so when it is not showing it comes off the total, and off the hand-hidden count only if it was hidden by
 *  hand (not by a filter). */
export function hiddenCounts(total: number, shown: number, byHand: number, titleStaysHidden: boolean, titleHandHidden: boolean): { n: number; byHand: number } {
  const n = total - shown;
  if (!titleStaysHidden || n <= 0) return { n, byHand };
  return { n: n - 1, byHand: titleHandHidden && byHand > 0 ? byHand - 1 : byHand };
}
