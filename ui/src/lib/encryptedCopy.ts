import type { Backend } from "./backend";

/** Before a save: whether the tab was made from an encrypted file's tab. The app holds the answer for every
 *  tab it makes, however it was made, so it is asked here and not only where a tab is opened. No answer
 *  counts as yes, so a failure never writes a plain file unasked. */
export async function offersEncryption(b: Pick<Backend, "encryptedCopy">, t: { id: number; encryptedCopy: boolean }): Promise<boolean> {
  t.encryptedCopy ||= await b.encryptedCopy(t.id).catch(() => true);
  return t.encryptedCopy;
}
