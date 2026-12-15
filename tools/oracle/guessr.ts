// Regenerate with tools/oracle/run.ps1 -Name guessr -Old E:\NemoraReborn\apps\desktop.
// The copies in guessr/ are the unchanged web utilities of 3.0.5.
import * as constants from './guessr/constants'
import { formatCandidateLabel, isCorrectGuess, normalizeGuessText } from './guessr/matching'
import { loadSongGuessrState, pushRecentSongId, saveSongGuessrState } from './guessr/persistence'
import { buildShareText } from './guessr/share'
import { applyRoundResult, createEmptyStats, getAverageWinAttempts, getMostMissedRounds, getWinPercentage } from './guessr/stats'

const strings = ['', '!!', 'Äté', 'a\u0301te', 'Пой, ёж!', 'пои еж', 'がっこう', 'かっこう',
  '東京 (live) [demo]', '東京', 'ΟΣ', 'İ', '① Ⅶ سباق', 'X (a(b)c) [d[e]f] z', '🎶', 'a[broken',
  '[only]', 'a—B\u0000C', 'x (one) y [two]z', '́⃣', '東京'.repeat(2000)]
const song = (i: number) => ({songId: 's' + i, title: strings[i], artists: ['Пой', strings[i], '']})
const matching = strings.flatMap((title,i) => {
  const answer = song(i)
  return [answer, {...song(0), songId:answer.songId}, {...answer,songId:'other',artists:['пои']},
    {...answer,songId:'other',artists:['[demo]', '']}, {...song(i ^ 1),artists:['Пой']},
    {...answer,songId:'copy',artists:[]}].filter(guess => guess.title !== undefined).map(guess =>
    ({answer, guess, key:normalizeGuessText(title), label:formatCandidateLabel(guess), correct:isCorrectGuess(answer,guess)}))
})
const share = Array.from({length:10}, (_,i) => Array.from({length:i+1}, (_,j) => {
  const attempts = Array.from({length:i}, (_,k) => ({kind:['skip','wrong','correct'][(k+j)%3]}))
  const label = strings[i]
  return {attempts, label, won:j%2===0, text:buildShareText(attempts,j%2===0,label)}
})).flat()

let stored: string | null
globalThis.window = {localStorage:{
  getItem: key => key === constants.SONG_GUESSR_STORAGE_KEY ? stored : null,
  setItem: (key,text) => { if(key===constants.SONG_GUESSR_STORAGE_KEY) stored=text }
}} as any
const save = state => { stored=null; saveSongGuessrState(state); return stored }
const stats = {...createEmptyStats(), gamesPlayed:4, wins:3, distribution:[1,2,0,0,0,0]}
const old = {version:1, stats:{...stats,skips:undefined,firstPlayedAt:undefined,recentRounds:undefined},
  recentSongIds:['x','y','x',null,{},0,'',' '],poolType:'playlist',poolId:'東京',fromMoment:true}
const rounds = Array.from({length:64}, (_,i) => ({...song(i%10), won:i%4===0, at:i+0.1, attempts:i, extra:1}))
const record = rounds[1]
const cases = [null, [], {}, {...old,version:2}, {...old,stats:null}, old,
  ...['unsure','genre','album',false,'library'].map(poolType=>({...old,poolType,poolId:'',fromMoment:1})),
  {...old, stats:{unknown:9, '42':'index', skips:-1, ...old.stats, firstPlayedAt:1.25, recentRounds:[
    null,{},[], {...record,at:-1},{...record,won:1},{...record,attempts:1.5},{...record,artists:[1]},...rounds]}},
  {...old, stats:{...stats,skips:'1',firstPlayedAt:-1,recentRounds:42},recentSongIds:rounds.map(x=>x.songId)},
  ...Object.keys(stats).flatMap(key => [null,-1,0.1,'0',[],[1,2,3,4,5,-1]].map(value =>
    ({...old,stats:{...stats,[key]:value}})))]
const persistence = ['', '{', '{"version":1,"stats":1e400}', ...cases.map(x=>JSON.stringify(x))].map(input => {
  stored = input
  const state = loadSongGuessrState()
  return {input, output:save(state), pushed:[undefined,-1,0,1,2.9,70,Infinity].map(cap => save(pushRecentSongId(state,'x',cap)))}
})
let current = createEmptyStats()
const results = Array.from({length:96}, (_,i) => {
  const result = {won:i%5 < 3, attemptIndex:[0,1,2,3,4,5,6,-2,0.3,2,40][i%11],
    skips:[0,2,6,-1,8,0.2,undefined][i%7], at:i*1000, answer:i%9===0 ? undefined : song(i%13)}
  current = applyRoundResult(current,result)
  const limit = [5,0,1,-1,20][i%5]
  return {result, output:JSON.stringify(current), percentage:getWinPercentage(current),
    average:getAverageWinAttempts(current), limit, missed:getMostMissedRounds(current,limit)}
})
console.log(JSON.stringify({constants, matching, share, persistence, results}))
