// Stands in for `utils/localStorage.ts`: the queue goes straight to the store.
import { store } from '../store';

export default {
  queue: {
    setQueue: (queue: typeof store.state.localStorage.queue) => {
      store.state.localStorage.queue = queue;
    }
  }
};
