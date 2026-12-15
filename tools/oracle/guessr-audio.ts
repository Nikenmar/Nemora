// Regenerate with tools/oracle/run.ps1 -Name guessr-audio -Old E:\NemoraReborn\apps\desktop.
// Store runs of repeated Float32 bit patterns so the two detectors get identical samples.
import { detectLeadingSilence } from './guessr/silence'
import { buildSnippetEnvelope, STOP_EPSILON_SECONDS } from './guessr/declick'
import { SONG_GUESSR_SNIPPETS } from './guessr/constants'

const run = (count:number, values:number[]) => {
  const bits = Array.from(new Uint32Array(new Float32Array(values).buffer))
  return {count,bits}
}
const quiet = (count:number) => run(count,[0])
const tone = (count:number, gain=0.5) => run(count,Array.from({length:16},(_,i)=>Math.sin(i*Math.PI/8)*gain))
const main = [quiet(1600),tone(3200)]
const signals = []
function check(channels, options={}, duration=60, sampleRate=8000) {
  const samples = channels.map(parts=>{
    const bits = new Uint32Array(parts.reduce((n,x)=>n+x.count,0))
    let pos = 0
    for (const part of parts) for(let i=0;i<part.count;i++) bits[pos++]=part.bits[i%part.bits.length]
    return new Float32Array(bits.buffer)
  })
  const expected = detectLeadingSilence({sampleRate, duration, numberOfChannels:samples.length,
    getChannelData: i=>samples[i]},options)
  signals.push({channels,options,duration,sampleRate,expected:String(expected)})
}
for(const channels of [[],[[]],[[quiet(480000)]], [[tone(48)]], [[tone(3000)]], [main],
  [main,[]],[main,[quiet(2400)]],[main,[quiet(1600),tone(3200,-0.5)]],
  [[quiet(800),run(1,[1]),quiet(3199),tone(640)]],
  [[quiet(800),run(640,[1,-1])]],[[quiet(800),tone(480)]],[[quiet(800),tone(640)]],
  [[quiet(800),tone(640,1e-8)]],[[quiet(800),tone(640,0.001)]],
  [[quiet(800),tone(640,0.003),tone(640,1)]],
  [[quiet(800),...Array.from({length:40},(_,i)=>tone(160,i/1024))]]]) check(channels)
for (const start of [1,159,160,320,480,800,1600,240320,240480,360000])
  check([[quiet(start),tone(10000)]])
for (const options of [{windowSeconds:0},{windowSeconds:0.0201},{windowSeconds:0.00001},
    {scanSeconds:0},{scanSeconds:0.279},{scanSeconds:0.28},{relativeDropDb:-4},{absoluteFloorDb:0},
    {sustainWindows:0},{sustainWindows:20.5},{preRollSeconds:0.2},{maxTrimSeconds:0.159},{maxTrimSeconds:0.16},
    {minRemainingSeconds:60}]) check([main],options)
for (const duration of [0,1,20.159,20.16,20.161]) check([main],{},duration)
for (const rate of [0,-1,1000,44100,48000]) check([[quiet(4410),tone(44100)]],{},60,rate)
// Twenty synthetic tracks with the same inputs used by the output timing test.
for(let i=0;i<20;i++) check([[quiet(800+i*160),tone(8000)]],{},24)
const envelopes = [-1,0,0.0005,0.004,0.008,0.018,0.1,1.875,10000].flatMap(offset =>
  [-1,0,0.0005,...SONG_GUESSR_SNIPPETS].map(length=>{
    const e = buildSnippetEnvelope(offset,length)
    return {offset,length, expected:[e.leadIn,e.rampIn,e.fadeOutAt,e.duration,e.startAt].map(String)}
  }))
console.log(JSON.stringify({signals,envelopes,epsilon:STOP_EPSILON_SECONDS}))
