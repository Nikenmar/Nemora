const updateQueueOnSongPlay = (
  queue: Queue,
  songId: string,
  playAsCurrentSongIndex: boolean,
  targetIndex?: number
): Queue => {
  const next: Queue = {
    ...queue,
    queue: [...queue.queue]
  };

  if (next.queue.length > 0) {
    // check if songId exists in the queue
    if (next.queue.indexOf(songId) !== -1) {
      if (playAsCurrentSongIndex) {
        // if playAsCurrentSongIndex is enabled, songId will be removed from the position it previously was and put next to the currentSongIndex to avoid messing up the queue when playing arbitrary songs from different places in the queue, result in continuing playing from that position rather than playing from previous song's position.
        if (next.currentSongIndex !== null) {
          // There is a currently playing song.
          const position = next.currentSongIndex + 1;
          if (next.queue[position] !== songId) {
            next.queue = next.queue.filter((id) => id !== songId);
            next.queue.splice(position, 0, songId);
          }
          next.currentSongIndex = position;
        } else next.currentSongIndex = next.queue.indexOf(songId);
      } else if (typeof targetIndex === 'number' && next.queue[targetIndex] === songId) {
        next.currentSongIndex = targetIndex;
      } else if (
        typeof next.currentSongIndex === 'number' &&
        next.queue[next.currentSongIndex] === songId
      ) {
        // Preserve the selected occurrence when the same songId appears multiple times in the queue.
      } else {
        next.currentSongIndex = next.queue.indexOf(songId);
      }
    } else {
      // songId not in the queue
      console.log(`song with id ${songId} is not present in the queue`);
      next.queue.push(songId);

      if (next.currentSongIndex !== null) next.currentSongIndex += 1;
      else next.currentSongIndex = 0;
    }
  } else if (next.queue.length === 0) next.queue.push(songId);

  return next;
};

export default updateQueueOnSongPlay;
