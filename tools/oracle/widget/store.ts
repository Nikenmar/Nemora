export const store = {
  state: {currentSongData:{}, player:{isCurrentSongPlaying:false},userData:{preferences:{enableObsWidget:false}}},
  push: () => {},
  subscribe(fn: () => void) { this.push = fn; }
};
