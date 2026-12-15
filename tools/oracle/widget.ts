import { store } from './widget/store';
import { applyAccent,applyCoverAccent,applyPlayingCover } from './widget/other/accentPalette';
import { reportUpNextToObsWidget, startObsWidgetFeed } from './widget/other/obsWidgetFeed';
import { soundStore,versionStore } from './widget/other/soundEffects';

const calls: unknown[] = [];
Object.assign(globalThis,{document:{adoptedStyleSheets:[]},CSSStyleSheet:class{replaceSync(){}},
  window:{api:{obsWidget:{
    setEnabled: async (enabled:boolean) => calls.push({enabled}),
    setState: (state:unknown) => calls.push({state})
  }}}});
const song={title:'春の夜',artists:[{name:'Кино'},{name:''},{name:'月'}],artworkPath:'https://example.org/1'};
const cover={hue:68,vividness:0.85};
const sound={semitones:-2,reverb:0.7};
const version={name:'Моя версия',sound,isChanged:false};
const steps: [string,any?][] = [
  ['start'],['push'],['song',song],['enabled',true],['push'],['playing',true],['playing',true],
  ['up',song],['up',song],['sound',sound],['version',version],['version',{...version,isChanged:true}],
  ['accent','violet'],['cover',cover],['playingCover',{hue:311,vividness:0.45}],['accent','green'],
  ['cover',null],['playingCover',null],['up',{title:'Solo'}],['up',null],['song',{}],['version',null],
  ['song',{title:'',artists:[{name:'А'}],artworkPath:''}],['enabled',false],['enabled',false],['enabled',true],
  ['enabled',false],['up',song],['playing',false],['song',song],['enabled',true],['up',null],
  ...Array.from({length:60},(_,i)=>['playingCover',{hue:i*6,vividness:i%5/4}] as [string,any]),
  ['song',{title:'a'.repeat(4096),artists:new Array(123).fill({name:'Б'})}],['push'],['enabled',false]
];
const results=steps.map(([op,value])=>{
  switch(op) {
    case 'start': startObsWidgetFeed();break;
    case 'enabled': store.state.userData.preferences.enableObsWidget=value;store.push();break;
    case 'playing': store.state.player.isCurrentSongPlaying=value;store.push();break;
    case 'song': store.state.currentSongData=value;store.push();break;
    case 'up': reportUpNextToObsWidget(value);break;
    case 'sound': soundStore.state=value;soundStore.push();break;
    case 'version': versionStore.state=value;versionStore.push();break;
    case 'accent': applyAccent(value);break;
    case 'cover': applyCoverAccent(value);break;
    case 'playingCover': applyPlayingCover(value);break;
    default: store.push();
  }
  return {op,value,calls:calls.splice(0)};
});
process.stdout.write(JSON.stringify(results));
