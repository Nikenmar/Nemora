// `utils/localStorage.ts` without its versions, checks and the text it writes: the functions playback
// calls, as they are there.
import { dispatch, store } from '../store';

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Any = any;
const getAllItems = () => store.state.localStorage;
const setAllItems = (storage: Any) => dispatch({ type: 'UPDATE_LOCAL_STORAGE', data: { ...storage } } as never);
const setItem = (itemType: string, type: string, data: Any) => {
  const storage = { ...getAllItems() };
  if (itemType in storage && type in storage[itemType]) {
    storage[itemType][type] = data;
    setAllItems(storage);
  }
};
const setPlaybackOptions = (type: string, data: Any) => setItem('playback', type, data);
const setCurrentSongOptions = (type: string, data: Any) => {
  const { currentSong } = getAllItems().playback;
  if (type in currentSong) {
    currentSong[type] = data;
    setPlaybackOptions('currentSong', currentSong);
  }
};
const setVolumeOptions = (type: string, data: Any) => {
  const { volume } = getAllItems().playback;
  if (type in volume) {
    volume[type] = data;
    setPlaybackOptions('volume', volume);
  }
};
export default {
  getAllItems,
  setItem,
  preferences: {
    setPreferences: (type: string, data: Any) => {
      const storage = getAllItems();
      setAllItems({ ...storage, preferences: { ...storage.preferences, [type]: data } });
    }
  },
  playback: { setPlaybackOptions, setCurrentSongOptions, setVolumeOptions },
  duels: {
    setDuelsData: (type: string, data: Any) => setItem('duels', type, data),
    getDuelsData: (type: string) => getAllItems().duels[type]
  },
  queue: {
    setQueue: (queue: Any) => setAllItems({ ...getAllItems(), queue }),
    setCurrentSongIndex: (index: number | null) => setItem('queue', 'currentSongIndex', index)
  },
  equalizerPreset: {
    setEqualizerPreset: (data: Any) => {
      const storage = getAllItems();
      storage.equalizerPreset = data;
      setAllItems(storage);
    }
  }
};
