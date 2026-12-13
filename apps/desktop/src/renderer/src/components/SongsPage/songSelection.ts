/**
 * Pure selection helpers backed by compact ordered keys (`OrderedSongKeys`).
 * Never mutates the input array and never uses `push(...hugeArray)` so 20k+ track
 * selections cannot overflow the JS call stack.
 */

const copyRangeInclusive = (orderedIds: readonly string[], start: number, end: number): string[] => {
  const out: string[] = [];
  if (start <= end) {
    for (let i = start; i <= end; i += 1) out.push(orderedIds[i]);
  } else {
    for (let i = start; i >= end; i -= 1) out.push(orderedIds[i]);
  }
  return out;
};

/**
 * Computes the next selection IDs matching `useSelectAllHandler` semantics across arbitrary pages:
 * - With `upToId`: selects inclusively from the last-added anchor to `upToId` in either direction.
 *   If the anchor is no longer in `orderedIds` (e.g. after a revision change), never mixes old
 *   indices — appends `upToId` if it exists in `orderedIds`.
 * - Without `upToId` (`Ctrl+A`): selects every ID in `orderedIds`, preserving the existing
 *   toggle-noop behavior when the exact count is already selected.
 */
export function computeNextSelection(
  currentSelections: readonly string[],
  orderedIds: readonly string[],
  upToId?: string
): string[] {
  const unique = new Set<string>();
  for (let i = 0; i < currentSelections.length; i += 1) {
    unique.add(currentSelections[i]);
  }

  if (upToId !== undefined) {
    if (currentSelections.length > 0) {
      const currIndex = orderedIds.indexOf(upToId);
      const lastAddedId = currentSelections[currentSelections.length - 1];
      const lastAddedIndex = lastAddedId !== undefined ? orderedIds.indexOf(lastAddedId) : -1;

      if (lastAddedIndex >= 0 && currIndex >= 0) {
        const range = copyRangeInclusive(orderedIds, lastAddedIndex, currIndex);
        for (let i = 0; i < range.length; i += 1) unique.add(range[i]);
      } else if (currIndex >= 0) {
        unique.add(upToId);
      }
    } else if (orderedIds.indexOf(upToId) >= 0) {
      unique.add(upToId);
    }
  } else if (orderedIds.length !== currentSelections.length) {
    for (let i = 0; i < orderedIds.length; i += 1) unique.add(orderedIds[i]);
  }

  return Array.from(unique);
}

/**
 * Builds the playable queue IDs from compact keys, excluding `blockedIndices` while preserving
 * exact order and duplicate occurrences.
 */
export function playableSongIdsFromKeys(keys: OrderedSongKeys): string[] {
  if (keys.blockedIndices.length === 0) return keys.ids.slice();
  const blocked = new Set<number>(keys.blockedIndices);
  const out: string[] = [];
  for (let i = 0; i < keys.ids.length; i += 1) {
    if (!blocked.has(i)) out.push(keys.ids[i]);
  }
  return out;
}
