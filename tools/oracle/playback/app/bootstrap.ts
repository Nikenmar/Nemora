// Stands in for `app/bootstrap.ts`: the player and its sound as it makes them, anew for each life.
import AudioPlayer from '../other/player';
import { PlaybackRecoveryLedger } from '../other/playbackRecovery';
import { registerSoundPlayer } from '../other/soundEffects';
import { store } from '../store';

export let player: AudioPlayer;
export let playbackRecovery: PlaybackRecoveryLedger;
export const boot = () => {
  player?.unsubscribeFromStoreEvents();
  player = new AudioPlayer();
  store.isForSound = true;
  registerSoundPlayer(player);
  store.isForSound = false;
  playbackRecovery = new PlaybackRecoveryLedger();
};
