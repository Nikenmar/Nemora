// Stands in for `utils/localStorage.ts`: the sound only writes the speed setting.
import { store } from '../store';

export default {
  setItem: (_slice: 'playback', _key: 'playbackRate', rate: number) => {
    store.state.localStorage.playback.playbackRate = rate;
  }
};
