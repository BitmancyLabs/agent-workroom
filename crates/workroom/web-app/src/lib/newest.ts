// Reads of one thing that may overlap, made without the query client (which keeps to the newest by itself): the server
// may answer the older one last, and an answer whose read began before the one that is shown must not replace it.
export function newest() {
  let begun = 0, shown = 0;
  return {
    /** Reads, and gives the answer to `show` unless one of a read begun later is shown already. Whether it was shown. */
    async read<T>(ask: () => Promise<T>, show: (answer: T) => void): Promise<boolean> {
      const mine = ++begun;
      const answer = await ask();
      if (mine < shown) return false;
      shown = mine;
      show(answer);
      return true;
    },
    /** Something newer than every read begun so far is shown: the answer to a change, say. */
    passed() { shown = ++begun; },
  };
}
