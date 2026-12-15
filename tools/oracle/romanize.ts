/*
 * Oracle: runs the 3.0.5 Romanization / Pinyin / Romaja libraries and predicates
 * (kuroshiro + kuromoji + wanakana, pinyin-pro + @neos21/detect-chinese, romaja)
 * on synthetic original corpora (450+ Japanese, 240+ Chinese, 240+ Korean,
 * all 11,172 Hangul syllables, all 532 jongseong x choseong sound-change pairs,
 * and 60+ mixed-script lines).
 *
 * Three mistakes of 3.0.5 are corrected, where a comment says NATIVE.
 *
 * Every line is newly written synthetic text (no real song lyrics, no user data).
 *
 * Regenerate from the worktree root:
 *   tools/oracle/run.ps1 -Name romanize -Old E:\NemoraReborn\apps\desktop
 */
import { join } from 'node:path';
import Kuroshiro from '@sglkc/kuroshiro';
import KuromojiAnalyzer from '@sglkc/kuroshiro-analyzer-kuromoji';
import kuromoji from '@sglkc/kuromoji';
import ViterbiLattice from '@sglkc/kuromoji/src/viterbi/ViterbiLattice';
import { toRomaji } from 'wanakana';
import { pinyin } from 'pinyin-pro';
import detectChinese from '@neos21/detect-chinese';
import { romanize as romajaRomanize } from 'romaja/src/romanize.js';
import isHangul from 'romaja/src/hangul/isHangul.js';
import parseLyrics, { INSTRUMENTAL_LYRIC_IDENTIFIER } from './app-lyrics/src/common/parseLyrics';

// NATIVE: kuromoji counts a word it does not know in UTF-16 units and everything else in characters,
// so a row of emoji reached over the characters after it, and they were missing from the line.
const append = ViterbiLattice.prototype.append;
ViterbiLattice.prototype.append = function (node: { length: number; surface_form: string }) {
  node.length = [...node.surface_form].length;
  append.call(this, node);
};

// NATIVE: sounds of other languages, which WanaKana spells letter by letter (ヴァ "vua", ティ "tei").
const FOREIGN: Record<string, string> = {
  ゔぁ: 'va',
  ゔぃ: 'vi',
  ゔぇ: 've',
  ゔぉ: 'vo',
  ふぁ: 'fa',
  ふぃ: 'fi',
  ふぇ: 'fe',
  ふぉ: 'fo',
  てぃ: 'ti',
  てゅ: 'tyu',
  とぅ: 'tu',
  でぃ: 'di',
  でゅ: 'dyu',
  どぅ: 'du',
  うぃ: 'wi',
  うぇ: 'we',
  うぉ: 'wo',
  いぇ: 'ye',
  つぁ: 'tsa',
  つぃ: 'tsi',
  つぇ: 'tse',
  つぉ: 'tso',
  くぁ: 'kwa',
  くぃ: 'kwi',
  くぇ: 'kwe',
  くぉ: 'kwo',
  ぐぁ: 'gwa',
  すぃ: 'si',
  ずぃ: 'zi',
};
const ROMAJI: Record<string, string> = { '「': '「', '」': '」' };
for (const [kana, romaji] of Object.entries(FOREIGN)) {
  ROMAJI[kana] = romaji;
  ROMAJI[`っ${kana}`] = romaji[0] === 'y' ? romaji : romaji[0] + romaji;
  if (romaji[0] === 'w') ROMAJI[`ん${kana}`] = `n${romaji}`;
  if (romaji[0] === 'y') ROMAJI[`ん${kana}`] = `n'${romaji}`;
}

const STRS_TO_REPLACE = ['  ', ' ,', ' .', ' ?', ' !', ' ;', ' )', '( '];
const STRS_REPLACE = [' ', ',', '.', '?', '!', ';', ')', '('];

const cleanSpacing = (text: string): string => {
  // NATIVE: 3.0.5 went over the line once, which leaves two spaces of three.
  let out = text.replace(/ {2,}/g, ' ');
  for (let j = 0; j < STRS_TO_REPLACE.length; j += 1) {
    out = out.replaceAll(STRS_TO_REPLACE[j], STRS_REPLACE[j]);
  }
  return out.trim();
};

// Exact predicates from apps/desktop/src/platform/core/lyrics/*.ts
const hasJapaneseConvertible = (str: string): boolean => {
  if (!str) return false;
  for (const c of str) {
    if (Kuroshiro.Util.isJapanese(c)) return true;
  }
  return false;
};

const hasPinyinConvertible = (str: string): boolean => {
  if (!str) return false;
  const detection = detectChinese.detect(str);
  if (detection.language === 'cn') return true;
  for (let i = 0; i < str.length; i += 1) {
    if (pinyin(str[i]) != str[i]) return true;
  }
  return false;
};

const convertPinyinText = (str: string): string =>
  cleanSpacing(pinyin(str, { nonZh: 'consecutive' }));

const hasRomajaConvertible = (str: string): boolean => {
  if (!str) return false;
  for (const c of str) {
    if (isHangul(c)) return true;
  }
  return false;
};

const convertRomajaText = (
  str: string
): { ok: true; value: string } | { ok: false; error: string } => {
  try {
    return { ok: true, value: romajaRomanize(str).trim() };
  } catch (err) {
    return { ok: false, error: err instanceof Error ? err.message : String(err) };
  }
};

// ============================================================================
// Synthetic Japanese corpus (450+ original lines, zero real song lyrics)
// ============================================================================
const JAPANESE_LINES: string[] = [
  // --- Sounds of other languages and rows of emoji (what 3.0.5 got wrong) ---
  'ヴァイオリンとヴィーナスとヴェールとヴォーカル',
  'ファイト フィルム フェンス フォーク フュージョン',
  'ティー ディスコ トゥモロー ドゥ デュエット テュ',
  'サンウィッチ ウィンク ウェーブ ウォッチ イェイ ンイェ',
  'ツァ ツィ ツェ ツォ クァ クィ クェ クォーツ グァム スィ ズィ',
  'カッティング オッフェ ベッドゥ シェア ジェット チェック',
  '🎉🎉さくらが咲く',
  'さくら🎉🎉🎉歌う夜',
  'hello world さくら  二つ',
  // --- Ordinary sentences: daily life, seasons, weather, travel (60) ---
  '今日はよく晴れていて風が気持ちいいです。',
  '明日の朝は早起きして駅まで歩こうと思います。',
  '図書館で古い地図を借りて静かに読みました。',
  '窓の外では白い雲がゆっくり流れています。',
  '雨が降ってきたので傘をさして帰りました。',
  '冬の夜は空気が澄んで星がよく見えます。',
  '春の風が桜の花びらを運んでくれます。',
  '夏休みには海辺の小さな町へ旅に出かけます。',
  '秋の夕暮れは少し切ない気持ちになります。',
  'コーヒーを飲みながら新しい日記を書きました。',
  '電車の窓から見える山並みがとても綺麗でした。',
  '坂道を登ると青い海が一面に広がります。',
  '公園のベンチで猫が気持ちよさそうに眠っています。',
  '夕飯の支度をしながらラジオの音楽を聴きました。',
  '古い時計が静かな部屋で時を刻んでいます。',
  '机の上には読みかけの小説と鉛筆が置いてあります。',
  '友達から届いた手紙を何度も読み返しました。',
  '駅のホームで次の列車を待ちながら空を見上げました。',
  '橋の上から川面に映る街灯を眺めていました。',
  '寒い朝には温かい紅茶が一番嬉しいです。',
  '自転車のペダルを漕いで丘の上まで行きました。',
  '市場で新鮮な果物と野菜をたくさん買いました。',
  '木漏れ日の中を歩くと心が落ち着きます。',
  '夜の商店街は提灯の明かりで賑やかです。',
  '初めて訪れた港町で潮の香りを感じました。',
  '雨上がりのアスファルトに虹が映っていました。',
  '階段を一段ずつ上がりながら深呼吸しました。',
  '週末には美術館で水彩画の展示を見る予定です。',
  '遠くから踏切の音が小さく聞こえてきます。',
  '白いノートに思いついた言葉を書き留めました。',
  '午後の陽射しがカーテン越しに部屋を照らします。',
  '雪が静かに降り積もる音だけが響いていました。',
  '新しい靴を履いて知らない道を歩いてみました。',
  '夕立が過ぎたあとの空気はひんやりしています。',
  '本屋の棚の間をゆっくり巡るのが好きです。',
  '古いカメラで路地裏の風景を撮りました。',
  '朝の霧が少しずつ晴れて太陽が顔を出しました。',
  '川沿いの並木道は季節ごとに表情を変えます。',
  '小さなカフェの隅で静かに時間を過ごしました。',
  '夜更けに遠くの街の灯りを見つめていました。',
  '時計の針が十二時を回って新しい日が始まりました。',
  '風の強い日は洗濯物が飛ばないように気をつけます。',
  '長いトンネルを抜けると一面が雪景色でした。',
  '駅前の広場で待ち合わせをして映画を観ました。',
  '季節の変わり目は体調を崩しやすいので注意しましょう。',
  '手作りのパンの焼ける匂いが部屋いっぱいに広がります。',
  '古いアルバムを開くと懐かしい思い出が蘇ります。',
  '静かな湖のほとりで鳥のさえずりを聞きました。',
  '傘を忘れてしまったので軒下で雨宿りをしました。',
  '夕焼け空がオレンジ色から深い紫へと変わります。',
  '夜空に浮かぶ満月が白い光を投げかけています。',
  '早朝の市場は威勢のいい声で活気に満ちています。',
  '古い木造の駅舎には独特の温もりがあります。',
  '長い手紙の最後にまた会おうと書き添えました。',
  '波の音を聞きながら砂浜を裸足で歩きました。',
  '森の奥から涼しい風が吹き抜けていきます。',
  '冬の朝は吐く息が白く見えて季節を感じます。',
  '新しい季節の始まりに少しだけ胸が高鳴ります。',
  '忘れ物がないか出発前にもう一度確認しました。',
  'ゆっくり休んだおかげで元気が戻ってきました。',

  // --- Song-like lines: short, repeated, poetic, emotional refrains (70) ---
  '光の中へ',
  '風に吹かれて',
  'ずっとずっと待っていた',
  'もう一度だけ会いたい',
  '夜を越えて走れ',
  '遠く遠く離れても',
  '君の声が響いてる',
  '涙を拭いて笑おう',
  '終わらない夢を見て',
  '静かな夜に溶けていく',
  'ああ ああ 届かない',
  'まだまだ終わらないよ',
  'ひらり ひらり 舞い落ちる',
  'きらり きらり 光る星',
  'ゆらり ゆらり 揺れる影',
  'さらり さらり 流れる雲',
  'ねえ 聞こえてる？',
  'ほら 前を向いて',
  'さあ 行こう 次の場所へ',
  'もう振り返らないで',
  '言葉にならない想い',
  '胸の奥で鳴る鼓動',
  '雨音だけがリズムを刻む',
  '星屑の海を泳いで',
  '朝焼けが世界を染める',
  '手のひらからこぼれる砂',
  '消えない記憶を抱きしめて',
  '明日の扉を開けよう',
  '灰色の空を突き抜けて',
  '青い風に名前を呼んだ',
  '何度も何度も呼びかけた',
  'ただそれだけでよかった',
  'いつかまた巡り会える',
  '時が止まればいいのに',
  '壊れそうな心を抱えて',
  '眩しい朝がやってくる',
  '迷いながらも歩き出す',
  '小さな約束を覚えてる',
  '赤い夕日が沈む頃に',
  '白い息が空へ消える',
  '暗い部屋に灯る明かり',
  '二人だけの秘密の地図',
  '誰も知らない場所まで',
  '翼がなくても飛べるはず',
  '失くした鍵を探してる',
  '乾いた喉を潤す水のように',
  '眠れない夜を数えて',
  '遠い花火が夜空に咲いた',
  '季節が巡っても変わらない',
  '君が笑えばそれでいい',
  'もしも願いが叶うなら',
  'たった一言でいいから',
  '声がかれるまで叫んだ',
  '足跡を辿って戻ろう',
  '夢の続きを描き出そう',
  '時計の針を巻き戻せたら',
  '心の窓を少し開けて',
  '冷たい雨に打たれながら',
  '温かい手が背中を押した',
  '虹の向こう側を見に行こう',
  '静寂が包む午前三時',
  '硝子の靴はもう要らない',
  '風の向くまま気の向くまま',
  '色褪せない写真を胸に',
  '新しい歌を口ずさむ',
  '涙の跡に花が咲く',
  'どこまでも続く水平線',
  'この瞬間にすべてを懸けて',
  'さよならの代わりに手を振る',
  'また明日ねと微笑んだ',

  // --- Verbs with 助動詞 う/ウ and small っ/ッ (kuroshiro patchTokens stress!) (55) ---
  '行こう',
  '歩こう',
  '走ろう',
  '歌おう',
  '笑おう',
  '眠ろう',
  '見よう',
  '食べよう',
  '始めよう',
  '忘れよう',
  '探そう',
  '話そう',
  '泳ごう',
  '飛ぼう',
  '飲もう',
  '待とう',
  '立とう',
  '書こう',
  '聞こう',
  '戻ろう',
  '変えよう',
  '信じよう',
  '守ろう',
  '一緒に未来へ進もう。',
  '今夜はゆっくり休もうね。',
  '明日またここで会おうよ。',
  'みんなで大きな声で歌おう！',
  '新しい物語を始めようか。',
  '走って走って追いついた',
  '待っててくれてありがとう',
  '笑って泣いて強くなった',
  '歌って踊って夜が明けた',
  '止まって見上げた星空',
  '帰ってすぐに眠ってしまった',
  '知っていたのに言えなかった',
  '持っていた傘を閉じた',
  '立って歩いて振り返った',
  '買って帰った甘いお菓子',
  '作ってくれた温かいスープ',
  '勝っても負けても悔いはない',
  '切って貼って形にした',
  '酔って語って朝になった',
  '降ってきた雨に濡れた',
  '乗った電車が動き出す',
  '光った星を見逃した',
  'きっと大丈夫だよ',
  'ずっとそばにいるよ',
  'そっと手を伸ばした',
  'もっと遠くへ行きたい',
  'やっと辿り着いた場所',
  'びっくりして声が出た',
  'あっ！忘れた！',
  'まっすぐ進め',
  'ちょっと待って！',
  'やっぱり君が好きだ',

  // --- Katakana, loanwords, long vowels, foreign sounds (55) ---
  'コーヒーとトーストの朝ごはん',
  'パーティーの音楽が止まらない',
  'スーパーマーケットでリンゴを買う',
  'ギターとベースとドラムのセッション',
  'リズムに合わせてステップを踏もう',
  'ヴァイオリンの音色が響き渡る',
  'ヴィジョンを描いてスタートする',
  'ヴェールを脱いだ新しい世界',
  'ヴォーカルの声が心に刺さる',
  'ファンタジーのような不思議な夢',
  'フィルムに残した夏の記録',
  'フェスティバルの夜に踊ろう',
  'フォークソングを弾き語る',
  'ティッシュとハンカチをポケットに',
  'ディスコのミラーボールが回る',
  'ウィスキーの氷がカランと鳴る',
  'ウェディングの鐘が遠くで鳴る',
  'ウォーターフロントの夜景を見る',
  'シェイクを飲みながらドライブ',
  'ジェリーのように透き通る海',
  'チェロの低い音が胸に響く',
  'ツァーリの時代の古い建築',
  'トゥモローへ繋ぐメロディー',
  'ドゥーワップのコーラスが流れる',
  'コンピューターとキーボードとマウス',
  'スマートフォンにメッセージが届く',
  'ヘッドフォンから流れるシンセサイザー',
  'エレキギターのディストーション',
  'アコースティックなサウンドが好き',
  'ハーモニーが重なる瞬間',
  'アンコールに応えてステージへ',
  'スポットライトが僕らを照らす',
  'マイクロフォンを握りしめて',
  'アルバムのラストトラックを聴く',
  'プレイリストをお気に入りで満たす',
  'シャッフル再生で偶然の出会い',
  'ボリュームを少し上げてみよう',
  'イコライザーで低音を強調する',
  'オーケストラの壮大なフィナーレ',
  'ジャズクラブの片隅でサックスを聴く',
  'クラシックピアノの繊細なタッチ',
  'ロックンロールで夜を吹き飛ばせ',
  'バラードが静かに涙を誘う',
  'テンポを上げて駆け抜けよう',
  'メトロノームが一定に時を刻む',
  'シーソーみたいに揺れる気持ち',
  'ジェットコースターのような毎日',
  'ネオンライトが雨に滲むストリート',
  'カフェラテの泡に描いたハート',
  'アイスクリームが溶ける前に食べよう',
  'カレンダーをめくる音が響く',
  'エスカレーターで地上へ上がる',
  'エレベーターの扉が静かに閉まる',
  'シャワーを浴びてリフレッシュした',
  'パズルみたいに噛み合うピース',

  // --- English mixed inside Japanese (35) ---
  '今夜は Dance with me',
  'Baby 君の瞳に映る空',
  'OH YEAH 叫べこの夜に',
  'La la la 歌い続けよう',
  'One more time もう一度だけ',
  'Good night 静かな夢の中へ',
  'Hello world 新しい朝が来た',
  'Step by step 少しずつ前へ',
  'Don\'t stop the music 鳴り止まない',
  'Thank you いつもそばにいてくれて',
  'My heart 鼓動が早くなる',
  'Starlight 照らして暗い道を',
  'Let\'s go まだ見ぬ世界へ',
  'Forever 忘れないこの季節',
  'Hold on 離さないでその手を',
  'Dreaming 醒めない夢の続き',
  'Midnight 午前二時のハイウェイ',
  'Sunshine 眩しい光の中で',
  'Rainy day 傘もささずに歩いた',
  'Goodbye さよならは言わないよ',
  'Please tell me 本当の気持ちを',
  'Everyday 繰り返す日々の中で',
  'Tonight 二人だけのステージ',
  'Check it out 準備はいいかい？',
  'Wake up 目を覚ませ今すぐ',
  'Slow down 焦らなくていいんだよ',
  'Keep going 諦めないで進もう',
  'Fly high 風に乗って空高く',
  'Never give up どんな壁も越えて',
  'Sweet memories 甘い思い出ばかり',
  'OK! それでいこう！',
  'BGMが静かに流れている',
  'DJが次のレコードをかけた',
  'CDとLPを棚に並べた',
  'Rock & Roll が響く夜',

  // --- Particles, ん before vowels/y, homographs (35) ---
  '私は東京へ行きます。',
  '彼は本を読んでいました。',
  'これは君のための歌だよ。',
  '海へ山へ旅を続けよう。',
  '空は青く海は広い。',
  '音楽を聴くことが何より好きです。',
  '恋愛の小説を一晩で読み終えた。',
  '全員が笑顔で拍手を送った。',
  '原因を調べて解決策を考えた。',
  '信用できる仲間と一緒に働く。',
  '今夜は綺麗な三日月が出ている。',
  '案内板を見て道を確認した。',
  '観音様の境内は静まり返っていた。',
  '親愛なる友人へ近況を伝える。',
  '新芽が春の日差しを浴びて伸びる。',
  '散歩の途中で古い神社を見つけた。',
  '新聞を広げながら朝のお茶を飲む。',
  '運命の出会いだと感じた瞬間だった。',
  '天気予報では午後から雨になるらしい。',
  '元気を出して明日も頑張ろう。',
  'こんにちは、はじめまして。',
  'こんばんは、おやすみなさい。',
  'それではまた会いましょう。',
  'ここでは静かにしてください。',
  'そちらへ行くのは初めてです。',
  '日本橋から新宿まで歩いてみた。',
  '明日も明後日も晴れが続く。',
  '一日中ずっと雨が降り続いた。',
  '大人になっても忘れない風景がある。',
  '今日という日を大切に生きよう。',
  '上手に弾けるようになるまで練習した。',
  '下手でも心を込めて歌えば伝わる。',
  '風が吹けば葉が揺れる。',
  '行かなければならない場所がある。',
  '食べても食べてもお腹がすく。',

  // --- Numbers, counters, fullwidth digits, dates (30) ---
  '一二三四五六七八九十',
  '百千万億の星が瞬く',
  '一人で歩く夜の道',
  '二人で分け合う傘の下',
  '三日月の夜に願いをかけた',
  '四月の風が頬を撫でる',
  '五時のチャイムが町に響く',
  '六本木の夜景を見下ろす',
  '七回目の挑戦で成功した',
  '八匹の子猫が日向ぼっこしている',
  '九歳の夏に見た花火',
  '十分待っても来なかった',
  '二十歳の記念に写真を撮った',
  '百円玉を握りしめて走った',
  '千円札と小銭を財布に入れた',
  '2026年12月15日の記録',
  '3.14159は円周率の近似値',
  '100%の本気を見せてやる',
  '第1章から第10章まで読んだ',
  '24時間365日いつでも開いている',
  '１２３４５６７８９０',
  'ＡＢＣＤＥＦＧ　ａｂｃｄｅｆｇ',
  '３時１５分に駅で集合しよう',
  '５０％オフの看板を見つけた',
  '０から始める新しい挑戦',
  '一ヶ月後にまた連絡します',
  '三ヶ所の美術館を巡った',
  '五ヵ年計画で街が生まれ変わる',
  '千年の時を越えて残る寺',
  '何百回でも立ち上がれる',

  // --- Punctuation, brackets, quotes, spacing, emoji, symbols (35) ---
  '「おはよう」と君が言った。',
  '『銀河の旅』という本を読んだ。',
  '（小さな声で囁いた）',
  '(括弧の中の言葉) を忘れないで',
  'ねえ , 聞いて ! 本当に ? うそ ; だよ .',
  'これ ( あれ ) それ ( どれ )',
  '春・夏・秋・冬、それぞれの色',
  'どうして！？信じられない！',
  'あのね……言いたいことがあるんだ。',
  'どこまでも〜遠くまで〜',
  'あーあ、また雨かー。',
  'うーん、どうしようかな…',
  '全角　スペース　が　入った　文',
  '複数   スペース   の   テスト',
  '  前後に空白がある行  ',
  '桜が咲いた🌸春が来た✨',
  '音楽を鳴らそう🎵ギターを弾いて🎸',
  '夜の星🌙と輝く月⭐',
  '♪ 静かなメロディー ♪',
  '☆きらめく星空★願いを込めて♡',
  '東→西、北→南へ旅をする※注意',
  '燃える心🔥と冷たい雪❄️と青い海🌊',
  'ピアノ🎹の音色が部屋に広がる',
  '「えっ！」「本当？」「うん、本当だよ。」',
  'A、B、Cの三つの選択肢がある。',
  '1. 朝起きる; 2. 顔を洗う; 3. 出かける.',
  '君の笑顔：それが僕の宝物！',
  '［重要］明日のお知らせです。',
  '｛波括弧｝と【隅付き括弧】',
  '！？！？ 驚きの連続だ！',
  'ーー長いダッシューー',
  '・中黒・で・区切る・言葉',
  '「ただいま」「おかえり」の温かさ',
  '笑って (笑) 泣いて (泣)',
  '行こう\tタブ区切り\tテスト',

  // --- Half-width katakana (25) ---
  'ｱｲｳｴｵｶｷｸｹｺ',
  'ｻｼｽｾｿﾀﾁﾂﾃﾄ',
  'ﾅﾆﾇﾈﾉﾊﾋﾌﾍﾎ',
  'ﾏﾐﾑﾒﾓﾔﾕﾖﾗﾘﾙﾚﾛﾜｦﾝ',
  'ｶﾞｷﾞｸﾞｹﾞｺﾞｻﾞｼﾞｽﾞｾﾞｿﾞ',
  'ﾀﾞﾁﾞﾂﾞﾃﾞﾄﾞﾊﾞﾋﾞﾌﾞﾍﾞﾎﾞ',
  'ﾊﾟﾋﾟﾌﾟﾍﾟﾎﾟ',
  'ｧｨｩｪｫｬｭｮｯｰ',
  'ｺｰﾋｰを飲みながら',
  'ﾗﾌﾞｿﾝｸﾞが流れる夜',
  '東京ｱｲﾗﾝﾄﾞへようこそ',
  'ﾐｭｰｼﾞｯｸﾌﾟﾚｲﾔｰで聴く',
  'ﾀﾞﾝｽとﾘｽﾞﾑの祭典',
  'ﾋﾟｱﾉとｷﾞﾀｰの二重奏',
  'ｻｸﾗ咲く季節に',
  'ﾄｳｷｮｳﾀﾜｰの明かり',
  'ｳﾞｧｲｵﾘﾝの音色',
  'ﾃｨｯｼｭとﾊﾝｶﾁ',
  'ﾌｧﾝﾀｼﾞｰの世界',
  'ｱﾆﾒとﾏﾝｶﾞの街',
  'ｽﾀｰﾗｲﾄの下で',
  'ﾒﾛﾃﾞｨｰを口ずさむ',
  'ﾊｰﾓﾆｰが響く',
  'ﾅｲﾄﾄﾞﾗｲﾌﾞに出かけよう',
  'ﾊﾛｰﾜｰﾙﾄﾞ！',

  // --- Old kanji (kyujitai), rare kanji, iteration marks, archaic kana (30) ---
  '舊い國の學問を修める',
  '櫻の花が澤の邊に咲く',
  '龍と龜の古い傳説を讀む',
  '螢の光が靜かな夜に揺れる',
  '鐵の驛から蒸氣機關車が出る',
  '劍を収めて平和を願う',
  '萬の星が廣い空に輝く',
  '美しい繪を見て氣持ちが樂になる',
  '戀の歌は時代が變わっても殘る',
  '疊の部屋で温かい茶を飲む',
  '藥と醫の知恵を次の世代へ',
  '藝を極める道は長く險しい',
  '寶を求めて遠い島へ渡る',
  '寫眞の中に當時の風景が生きる',
  '實りの秋に感謝を捧げる',
  '聲を合わせて歡びの歌を歌う',
  '鹽の香る濱邊で風を浴びる',
  '瀧の音と鳥の聲が響く谷',
  '人々が行き交う賑やかな通り',
  '日々の積み重ねが未来を作る',
  '時々立ち止まって空を見る',
  '様々な色が混ざり合う夕焼け',
  '星々が瞬く山々の稜線',
  '木々が揺れる国々の風景',
  'ゐろはにほへとちりぬるを',
  'ゑひもせすん',
  'ヰタ・セクスアリスとヱビス',
  'ゔぁいおりんとヴぃおら',
  'ゕとゖとヵとヶの違い',
  '𠀋と漢字の拡張文字テスト',

  // --- Proper names: invented people & Japanese places (25) ---
  '佐藤健太は毎朝公園を走る。',
  '高橋美咲がピアノを演奏した。',
  '渡邊悠真と鈴木陽菜が話している。',
  '田中翔太は京都の大学に通っている。',
  '山本結衣が新しい絵を完成させた。',
  '中村蓮と小林さくらが駅で会った。',
  '伊藤大輔は横浜の港が好きだ。',
  '加藤葵が図書館で本を探している。',
  '吉田陸と山田芽依が笑っている。',
  '佐々木湊は北海道へ旅行に行った。',
  '東京から大阪まで新幹線で行く。',
  '京都の古い寺と奈良の鹿を見た。',
  '沖縄の青い海と白い砂浜。',
  '富士山の頂上に雪が積もった。',
  '渋谷と新宿の夜景は眩しい。',
  '札幌の雪まつりを一度見てみたい。',
  '福岡の屋台で温かい麺を食べた。',
  '名古屋城の金の鯱を見上げた。',
  '鎌倉の大仏と江ノ島の夕日。',
  '箱根の温泉で旅の疲れを癒す。',
  '日光の杉並木を静かに歩く。',
  '浅草の雷門の前で写真を撮った。',
  '秋葉原で古いレコードを探した。',
  '金沢の庭園に雪吊りが映える。',
  '広島の海と厳島の赤い鳥居。',

  // --- Edge cases & OOV / unknown-word stress (30) ---
  '',
  '   ',
  'Hello World 123',
  '♪',
  'あ',
  'ア',
  '山',
  'っ',
  'ッ',
  'ー',
  'ん',
  'ン',
  'っっっ',
  'ーーー',
  'んんん',
  'ぁぃぅぇぉゃゅょ',
  'ァィゥェォャュョ',
  'ネモラプレイヤーで聴く新曲',
  'クァンタムシンセサイザーX99',
  'ぽよぽよふわふわもこもこ',
  'キラキラドキドキワクワク',
  '超絶技巧ギタリスト爆誕',
  '異世界転生ファンタジー物語',
  '電脳都市ネオトウキョウ2099',
  '月影桜花乱舞ノ章',
  '曖昧模糊とした記憶の断片',
  '魑魅魍魎が跋扈する森',
  '躑躅の花が咲く崖の上',
  '薔薇と檸檬と珈琲と憂鬱',
  '儚い夢に耽溺する夜'
];

// ============================================================================
// Synthetic Chinese corpus (240+ original lines, zero real song lyrics)
// ============================================================================
const CHINESE_LINES: string[] = [
  // --- Ordinary sentences & daily scenes (45) ---
  '今天天气真好，微风轻轻吹过树梢。',
  '明天早上我想早点起床去公园散步。',
  '窗外下着小雨，屋里弥漫着茶香。',
  '晚霞把西边的天空染成了橘红色。',
  '夜晚的城市灯火通明，车流像银河一样。',
  '春天的花朵在阳光下慢慢绽放。',
  '夏天的傍晚总有阵阵凉风吹来。',
  '秋天的落叶铺满了安静的小路。',
  '冬天的第一场雪静静地落了下来。',
  '我喜欢在图书馆的角落里安安静静地看书。',
  '火车穿过长长的隧道，眼前突然豁然开朗。',
  '海浪一遍又一遍地拍打着金色的沙滩。',
  '古老的石桥横跨在清澈的小河上。',
  '山顶的空气格外清新，远处的云海翻涌。',
  '桌上放着一杯热咖啡和一本未读完的小说。',
  '朋友寄来的明信片上写着温暖的祝福。',
  '周末我和家人一起去市场买了新鲜的水果。',
  '清晨的薄雾渐渐散去，太阳露出了笑脸。',
  '巷子深处传来阵阵吉他声和轻快的歌声。',
  '旧相册里藏着许多珍贵的童年回忆。',
  '时钟的指针慢慢走向午夜十二点。',
  '我们在湖边坐了很久，看着倒影轻轻晃动。',
  '雨停以后，空气里带着泥土和青草的味道。',
  '街角那家小小的书店总是亮着暖黄的灯光。',
  '骑着自行车穿过林荫大道感觉非常自由。',
  '远方的灯塔在黑夜里为船只指引方向。',
  '这首曲子的旋律温柔得像月光一样。',
  '翻开崭新的一页，写下今天的所思所想。',
  '微凉的晚风拂过面颊，让人瞬间清醒。',
  '厨房里飘出刚出炉的面包香气。',
  '院子里的老槐树陪伴我们度过了许多夏天。',
  '天空中划过一颗流星，我默默许下心愿。',
  '沿着河岸一直向前走，就能看到日落。',
  '古老的钟楼准时敲响了傍晚的钟声。',
  '把烦恼暂时放下，好好享受此刻的宁静。',
  '每一段旅程都会留下独一无二的风景。',
  '认真听完这首歌，心情也变得明亮起来。',
  '云朵在蓝天上变换着各种奇妙的形状。',
  '小猫蜷缩在窗台上晒着午后的太阳。',
  '路灯拉长了行人的影子，夜色渐浓。',
  '山谷里回荡着清脆的鸟鸣和溪水声。',
  '不管走得多远，心里总记得回家的路。',
  '时间悄无声息地流逝，留下淡淡的痕迹。',
  '打开窗户让新鲜空气流进房间。',
  '今天的努力会成为明天的底气。',

  // --- Song-like lines: short, repeated, poetic (40) ---
  '星光洒满夜空',
  '风吹过你的发梢',
  '一次又一次呼唤你',
  '别害怕，我一直在',
  '穿过黑夜奔向黎明',
  '慢慢走，别回头',
  '心跳跟着节奏跳动',
  '雨落下来，声音很轻',
  '梦里开出白色的花',
  '远远的，远远的光',
  '如果时间可以停留',
  '把所有温柔留给你',
  '在人海里与你相遇',
  '回忆像电影一样回放',
  '轻轻唱着未完的歌',
  '天空忽然放晴了',
  '泪水化作微笑的光',
  '牵着你的手不放开',
  '越过山丘看见大海',
  '月色温柔地照亮窗台',
  '每一秒都值得铭记',
  '不再迷茫，勇敢前行',
  '听见风在耳边低语',
  '灯火阑珊处有人等待',
  '把心事折成纸飞机',
  '飞向蔚蓝的天际线',
  '季节轮回，初心未改',
  '这一刻世界安静了',
  '让音乐带走所有疲惫',
  '你的名字刻在心底',
  '走过风雨终见彩虹',
  '霓虹闪烁在潮湿的街头',
  '独自数着天上的星星',
  '晨光照亮沉睡的城市',
  '沉默中藏着千言万语',
  '告别昨天迎接明天',
  '脚步轻快地踏上旅途',
  '梦境与现实交织在一起',
  '留住这片刻的烟火',
  '唱吧唱吧，直到天亮',

  // --- Heavy polyphonic / heteronym stress (65) ---
  '我喜欢听音乐，这让我感到非常快乐。',
  '他慢慢长大了，漫长的黑夜也过去了。',
  '我在银行门口看见很多人正在行走。',
  '今天的天气还好，别忘了归还借来的书。',
  '我静静地看着窗外，突然远处着火了。',
  '面对困难时要沉着冷静，不要慌张。',
  '我觉得有点困了，早点回去睡觉吧。',
  '为了你的梦想，你要努力成为更好的自己。',
  '不管过了多少年，他依然像个少年一样。',
  '久别重逢的时刻显得格外重要。',
  '听到这个消息他很难过，那真是一场灾难。',
  '我们都去过首都，那里有很多古建筑。',
  '下午有一个重要会议，请会计部门参加。',
  '这里没有尽头，海水几乎淹没了礁石。',
  '树枝上只有一只小鸟在唱歌。',
  '我看见守门人正认真地看守着大门。',
  '房间打扫得很干净，大家干活真卖力。',
  '你应当小心一点，千万不要上当受骗。',
  '我发现风吹乱了她的长头发。',
  '蔚蓝的天空下留下一片空白。',
  '秋风吹落了树叶，他昨晚不小心落枕了。',
  '这段时间大家间隔一米排好队。',
  '分开之前记得补充足够的水分。',
  '他好像有很多不同的兴趣爱好。',
  '我相信这张老相片记录了真实的故事。',
  '花园里到处都是花，事情已经妥善处理了。',
  '湖面的倒影很清晰，走路小心别摔倒。',
  '这是一个古老的传说，也是一部精彩的传记。',
  '她在舞台上弹琴，电影里传来子弹的声音。',
  '先调节好呼吸，再调动全身的力量。',
  '数量虽然不多，但不要总是数落别人。',
  '清晨的朝阳照耀着我们前进的方向。',
  '草叶上挂满露水，太阳终于露面了。',
  '我望着他离去的背影，他肩上背着背包。',
  '把秘密藏起来，就像守护一座宝藏。',
  '气温突然下降，对手最终选择了投降。',
  '大家称赞这座建筑的设计非常对称。',
  '饭后去公园散步，感觉整个人都松散下来。',
  '他似乎想起了什么，脸色变得像雪似的。',
  '夜色更加深沉，演员们回到后台更衣。',
  '听到笑话大家忍俊不禁，但这里禁止喧哗。',
  '尽管前路漫长，我们还是走到了尽头。',
  '假如明天放假，我们就去海边玩。',
  '空气非常新鲜，这种植物在北方鲜见。',
  '这段文字可以省略，大家要学会自我反省。',
  '一切准备就绪，厨师把西瓜切开了。',
  '这家小店交通方便，东西也很便宜。',
  '请保持联系，弯腰把鞋带系紧。',
  '鲜花盛开在春天，妈妈帮我盛饭。',
  '这首动听的歌曲描绘了弯曲的小溪。',
  '孤单的旅人在草原上听说过单于的故事。',
  '知识需要日积月累，不要让自己太劳累。',
  '她轻轻转身，风车在微风中缓缓转动。',
  '漫长的等待像是一种折磨，远处有座旧磨坊。',
  '剧情迎来重大转折，别再折腾了。',
  '外面下着蒙蒙细雨，辽阔的蒙古草原很美。',
  '小树努力扎根，不要在原地无谓挣扎。',
  '把回忆埋藏在心底，不要总是互相埋怨。',
  '她的卷发很漂亮，桌上放着数学试卷。',
  '我们计划周末一起去湖上划船。',
  '院子里种着薄荷，他对名利看得很淡薄。',
  '温柔的和弦响起，台下观众轻声附和。',
  '少年在田野上奔跑，决定去远方投奔亲友。',
  '我们曾经一起学习，听曾祖父讲过去的故事。',
  '寒风让他浑身颤抖，心里感到一阵颤栗。',
  '她在话剧里扮演重要角色，坐在角落里背台词。',
  '感谢你给予的帮助，我把礼物送给你。',
  '他性格倔强却很坚强，从不勉强别人。',
  '我已经充分了解了情况，一切都准备好了。',
  '一行白鹭上青天，三重山水绕古村。',
  '一斗米和五更天都是古诗里常见的词。',

  // --- Tone sandhi for 一, 不, 了, 々, er-hua, ü/j/q/x/l/n (35) ---
  '一天一夜一心一意',
  '一年四季一起出发',
  '一样的梦一动不动',
  '看一看听一听想一想',
  '笑一笑走一走停一停',
  '说不说去不去来不来',
  '是不是好不好对不对',
  '不知道不要怕不会错',
  '不去想不回头不放弃',
  '第一名第十一天一十个',
  '零一和一十一的读法',
  '不的而且之后也还地',
  '一的而且之后也还是',
  '了解事情之后就笑了',
  '了不起的成就完成了',
  '山々水々与々字测试',
  '去旅行看绿色的森林',
  '女人轻轻哼着温柔的旋律',
  '月亮下面雪花轻轻飘落',
  '期待着去哪里看下雨',
  '一点儿小事别放在心上',
  '花园里的花儿开得真艳',
  '你去哪儿了，快到这儿来',
  '这个游戏真好玩儿呀',
  '鱼儿在清澈的水里游来游去',
  '云雀在蓝天上自由飞翔',
  '橘子和柚子摆满果盘',
  '聚集在一起分享快乐',
  '旋律悠扬而宁静',
  '略微倾斜的阳光照进屋里',
  '虐心的故事也有温暖结局',
  '旅途虽然遥远但充满希望',
  '绿色植物让房间充满生机',
  '裙摆在微风中轻轻摇曳',
  '全世界的星光为你闪烁',

  // --- Traditional Chinese, surnames, mixed English/numbers/punct/emoji (55) ---
  '風雨過後總會看見彩虹。',
  '夢境與記憶交織成溫柔的夜晚。',
  '時間流逝，但音樂永遠留存。',
  '星光閃爍，思念隨風飄向遠方。',
  '窗外飄著細雨，微笑著迎接明天。',
  '離別不是終點，而是下一次重逢的開始。',
  '聽見海浪的聲音，心情格外平靜。',
  '繁華的城市在深夜慢慢安靜下來。',
  '歐陽和司馬都是複姓。',
  '上官與諸葛是歷史上常見的姓氏。',
  '單、區、查、仇、曾、解這些姓氏很有趣。',
  'Baby 别离开，陪我走到天亮',
  'Tonight 在星光下一起跳舞',
  'Love 你 forever，永不改变',
  'Hello, 世界! 新的一天开始了',
  'One two three 跟着音乐拍手',
  'Good night 晚安，愿你好梦',
  'Music 让心灵自由飞翔',
  'Oh yeah! 这节奏太棒了!',
  '2026年12月15日，晴天',
  '365天里每一天都值得珍惜',
  '100%的真诚换来真正的友谊',
  '第1次听见这首歌就爱上了它',
  '99朵玫瑰摆在窗台边',
  '温度下降了3.5度，记得添衣',
  '你好 , 世界 !',
  '(回忆里的夏天) 真美好',
  '为什么 ? 告诉我 ; 别走 .',
  '这 ( 是 ) 一个 , 测试 !',
  '「星河」与『月影』',
  '等等……不要走——',
  '月亮🌙和星星✨照亮夜空',
  '🎶 一起唱歌吧 ❤️',
  '♪ 轻声哼唱 ♪',
  '１２３４５全角数字和中文',
  'ＡＢＣ全角字母与汉字混合',
  '桜和駅是日语常用汉字',
  '東京大阪京都的风景',
  '漢字のテストと中国語',
  '中文和𠀋扩展区汉字测试',
  '简体字与繁體字混在一起写',
  '  前后有空格的句子  ',
  '多个   空格   怎么   处理',
  '你好，世界！请问今天星期几？',
  '（括号里写着注释文字）',
  '《诗经》与《楚辞》流传千古。',
  '春眠不觉晓，处处闻啼鸟。',
  '白日依山尽，黄河入海流。',
  '床前明月光，疑是地上霜。',
  '海上生明月，天涯共此时。',
  '一行',
  '不',
  '一',
  '了',
  '々'
];

// ============================================================================
// Synthetic Korean corpus (240+ original lines, zero real song lyrics)
// ============================================================================
const KOREAN_LINES: string[] = [
  // --- Ordinary sentences: daily life, seasons, weather, travel (50) ---
  '오늘은 하늘이 맑고 바람이 시원합니다.',
  '내일 아침에는 일찍 일어나서 공원을 산책할 거예요.',
  '도서관에서 조용히 책을 읽으며 오후를 보냈습니다.',
  '창밖으로 하얀 구름이 천천히 흘러가고 있어요.',
  '비가 내리기 시작해서 우산을 쓰고 집으로 돌아왔습니다.',
  '겨울 밤에는 공기가 차갑고 별빛이 유난히 밝아요.',
  '봄바람이 불어오면 벚꽃 잎이 흩날립니다.',
  '여름 휴가에는 바다 근처의 작은 마을로 여행을 떠날 거예요.',
  '가을 저녁 노을은 마음을 따뜻하게 물들입니다.',
  '따뜻한 커피를 마시며 오늘의 일기를 썼습니다.',
  '기차 창문 너머로 보이는 산과 들판이 아름다웠어요.',
  '언덕을 올라가면 푸른 바다가 한눈에 펼쳐집니다.',
  '벤치 위에서 고양이가 편안하게 낮잠을 자고 있어요.',
  '저녁을 준비하면서 라디오에서 나오는 음악을 들었습니다.',
  '오래된 시계가 조용한 방 안에서 똑딱거립니다.',
  '책상 위에는 읽다 만 소설책과 연필이 놓여 있어요.',
  '친구에게서 받은 편지를 몇 번이나 다시 읽었습니다.',
  '지하철역에서 다음 열차를 기다리며 하늘을 올려다봤어요.',
  '다리 위에서 강물에 비친 가로등 불빛을 바라봤습니다.',
  '추운 아침에는 따뜻한 홍차 한 잔이 가장 반가워요.',
  '자전거 페달을 밟으며 강변 길을 신나게 달렸습니다.',
  '시장에서 신선한 과일과 채소를 가득 사 왔어요.',
  '나무 사이로 비치는 햇살을 받으며 걸으니 마음이 편안합니다.',
  '밤의 거리는 화려한 불빛과 사람들의 웃음소리로 가득해요.',
  '처음 찾아간 항구 도시에서 시원한 바다 냄새를 맡았습니다.',
  '비 온 뒤 젖은 길 위에 무지개가 살짝 비쳤어요.',
  '계단을 한 걸음씩 오르며 깊은 숨을 들이쉬었습니다.',
  '주말에는 미술관에서 수채화 전시회를 볼 예정이에요.',
  '멀리서 기차 지나가는 소리가 은은하게 들려옵니다.',
  '하얀 공책에 떠오른 생각들을 차곡차곡 적어 두었어요.',
  '오후의 햇빛이 커튼 사이로 방 안을 부드럽게 비춥니다.',
  '눈이 소리 없이 내리는 밤은 유난히 고요해요.',
  '새 운동화를 신고 처음 가 보는 골목길을 걸어 봤습니다.',
  '소나기가 지나간 뒤의 공기는 한결 상쾌해졌어요.',
  '서점의 책장 사이를 천천히 둘러보는 시간을 좋아합니다.',
  '오래된 필름 카메라로 골목의 풍경을 담았어요.',
  '아침 안개가 서서히 걷히며 햇살이 드러났습니다.',
  '강변 가로수길은 계절마다 다른 색으로 변해요.',
  '작은 카페 구석 자리에서 느긋하게 시간을 보냈습니다.',
  '늦은 밤 멀리 보이는 도시의 불빛을 바라보았어요.',
  '시계 바늘이 열두 시를 넘어 새로운 하루가 시작되었습니다.',
  '바람이 강한 날에는 창문을 단단히 닫아야 해요.',
  '긴 터널을 지나자 온 세상이 하얀 눈밭이었습니다.',
  '역 앞 광장에서 친구를 만나 영화를 함께 봤어요.',
  '환절기에는 감기에 걸리지 않도록 건강을 잘 챙겨야 합니다.',
  '갓 구운 빵 냄새가 온 집 안에 가득 퍼져요.',
  '옛날 사진첩을 펼치니 그리운 추억들이 떠올랐습니다.',
  '고요한 호숫가에서 새소리를 들으며 쉬었습니다.',
  '우산을 깜빡해서 처마 밑에서 비가 그치기를 기다렸어요.',
  '노을이 주황빛에서 짙은 보랏빛으로 물들어 갑니다.',

  // --- Song-like lines: short, repeated, poetic (50) ---
  '빛 속으로 걸어가',
  '바람에 실려 온 노래',
  '계속 계속 기다렸어',
  '다시 한 번만 만나고 싶어',
  '어두운 밤을 넘어 달려가',
  '멀리 멀리 떨어져 있어도',
  '너의 목소리가 들려와',
  '눈물을 닦고 웃어 보자',
  '끝나지 않을 꿈을 꾸며',
  '조용한 밤에 스며들어',
  '아아 아아 닿지 않아',
  '아직 끝나지 않았어',
  '살랑 살랑 흔들리는 꽃잎',
  '반짝 반짝 빛나는 별들',
  '천천히 천천히 걸어가자',
  '자 이제 앞으로 나아가',
  '더 이상 뒤돌아보지 마',
  '말로 다 할 수 없는 마음',
  '가슴 속에서 울리는 소리',
  '빗소리만 리듬을 맞추네',
  '별빛 바다를 헤엄쳐 가',
  '아침 해가 세상을 물들여',
  '손끝에서 흩어지는 모래',
  '지워지지 않을 기억을 안고',
  '내일의 문을 열어 보자',
  '회색 하늘을 뚫고 날아올라',
  '푸른 바람에 이름을 불렀어',
  '몇 번이고 몇 번이고 불렀어',
  '그저 그걸로 충분했어',
  '언젠가 다시 만날 수 있어',
  '시간이 멈추면 좋겠는데',
  '흔들리는 마음을 꼭 잡고',
  '눈부신 아침이 다가와',
  '망설이면서도 한 발 내디뎌',
  '작은 약속을 기억하고 있어',
  '붉은 노을이 지는 시간',
  '하얀 입김이 하늘로 사라져',
  '어두운 방에 켜진 작은 불빛',
  '둘만의 비밀 지도를 펼쳐',
  '아무도 모르는 곳까지',
  '날개가 없어도 날 수 있어',
  '잃어버린 열쇠를 찾고 있어',
  '잠 못 드는 밤을 세어 보네',
  '먼 불꽃놀이가 밤하늘에 피었어',
  '계절이 바뀌어도 변하지 않아',
  '네가 웃으면 그걸로 돼',
  '만약 소원이 이루어진다면',
  '단 한 마디면 충분하니까',
  '목소리가 쉴 때까지 외쳤어',
  '안녕 대신 손을 흔들어 줘',

  // --- Heavy phonological assimilation / sound-change & batchim stress (75) ---
  '신라와 천리와 한라산과 연락',
  '종로와 강릉과 대통령과 협력',
  '독립과 국립과 백록담과 학력',
  '압력와 십리과 섭리와 협력자',
  '국민과 작년과 학년과 먹는',
  '닫는과 믿는과 듣는과 웃는',
  '있는과 없는과 잡는과 뽑는',
  '앞문과 잎만과 밥물과 입맛',
  '국물과 부엌문과 깎는과 밖만',
  '꽃잎과 밭일과 홑이불과 나뭇잎',
  '앉아과 앉다과 앉는과 앉고',
  '많아과 많다과 많은과 많고',
  '읽어과 읽다과 읽는과 읽고',
  '삶아과 삶다과 삶는과 삶고',
  '넓어과 넓다과 넓은과 넓고',
  '밟아과 밟다과 밟는과 밟고',
  '외곬으로과 핥아과 읊어과 읊다',
  '싫어과 싫다과 싫은과 뚫어',
  '없어과 없다과 없는과 값어치',
  '넋이과 몫이과 삯이과 깎아',
  '있어과 갔다과 봤어과 했어',
  '같이과 붙어과 밭에과 밑에',
  '높이과 앞에과 잎이과 숲에',
  '놓아과 좋아과 낳아과 쌓아',
  '한국어와 음악과 강아지와 방언',
  '사랑해요와 안녕하세요와 감사합니다',
  '미안해요와 괜찮아요와 고마워요',
  '서울특별시와 부산광역시와 인천국제공항',
  '제주도와 경주와 강릉과 전주 한옥마을',
  '광화문과 남산타워와 한강공원',
  '김민준과 이서연과 박도윤과 최지우',
  '정하은과 강시우과 조예린과 윤서준',
  '어머니와 아버지와 할머니와 할아버지',
  '외국인과 회사원과 의사와 희망',
  '괴물과 쇠고기와 뵈어요와 최선',
  '화려한과 쾌활한과 왜곡과 궤도',
  '위험과 귀엽다과 추억과 원하다',
  '예쁘다과 계절과 시계와 혜성',
  '얘기하다과 걔와 섀도우',
  '여름과 겨울과 며칠과 별빛',
  '학교와 도서관과 박물관과 미술관',
  '컴퓨터와 스마트폰과 헤드폰과 스피커',
  '멜로디와 리듬과 하모니와 템포',
  '피아노와 기타와 바이올린과 드럼',
  '초콜릿과 아이스크림과 케이크와 커피',
  '일월 이월 삼월 사월 오월 유월',
  '칠월 팔월 구월 시월 십일월 십이월',
  '하나 둘 셋 넷 다섯 여섯 일곱 여덟 아홉 열',
  '월요일 화요일 수요일 목요일 금요일 토요일 일요일',
  '동서남북 사계절 춘하추동',
  '막내와 각막과 백만과 석류',
  '법률과 입력과 급류와 십년',
  '몇년과 윷놀이과 첫눈과 빗물',
  '설날과 칼날과 물난리와 일년',
  '권력과 분류와 언론과 난로',
  '왕릉과 정류장과 청룡과 영락',
  '금리와 심리과 음력과 감로',
  '발음과 바람과 사람과 사랑',
  '하늘과 구름과 노을과 별빛',
  '새벽과 아침과 점심과 저녁',
  '봄날과 여름밤과 가을비와 겨울눈',
  '약속과 추억과 소망과 희망',
  '기쁨과 슬픔과 설렘과 그리움',
  '시작과 끝과 만남과 이별',
  '햇빛과 달빛과 별빛과 불빛',
  '바닷가와 산길과 들판과 숲속',
  '웃음과 눈물과 한숨과 미소',
  '마음과 생각과 감정과 기억',
  '목소리와 발걸음과 손길과 눈빛',
  '꿈속에서 깨어나 현실로 돌아와',
  '찬란한 빛이 어둠을 가르고',
  '잔잔한 파도가 발끝에 닿아',
  '포근한 이불 속에서 눈을 감아',
  '시원한 바람이 땀을 식혀 줘',
  '달콤한 향기가 코끝을 스쳐',

  // --- Mixed English, numbers, punctuation, emoji, jamo edge cases (65) ---
  '오늘 밤 Dance with me',
  'Baby 네 눈빛에 빠져들어',
  'OH YEAH 소리 질러 지금 이 순간',
  'La la la 멈추지 않는 노래',
  'One more time 다시 한 번 더',
  'Good night 편히 잘 자요',
  'Hello world 새로운 아침이야',
  'Step by step 한 걸음씩 천천히',
  'Thank you 언제나 고마워',
  'Forever 잊지 못할 우리 계절',
  'Tonight 단 둘만의 무대 위',
  'Starlight 어둠을 밝혀 줘',
  'Dreaming 깨고 싶지 않은 꿈',
  'Goodbye 안녕은 말하지 마',
  '2026년 12월 15일 오늘의 기록',
  '365일 매일 너를 생각해',
  '100% 진심을 담아서 노래해',
  '제1장부터 제10장까지 다 읽었어',
  '24시간 언제든지 열려 있어요',
  '3.14 원주율과 99개의 별',
  '안녕 , 세상 !',
  '(기억 속의 여름) 참 좋았지',
  '왜 ? 말해 줘 ; 가지 마 .',
  '「별빛」과 『달빛』 사이',
  '잠깐만…… 할 말이 있어——',
  '벚꽃🌸이 피고 별✨이 빛나',
  '음악🎵을 틀고 춤을 춰요🎸',
  '달🌙과 별⭐ 아래에서',
  '♪ 조용한 멜로디 ♪',
  '  앞뒤에 공백이 있는 문장  ',
  '여러   개의   공백   테스트',
  '１２３４５ 전각 숫자와 한글',
  'ＡＢＣ 전각 알파벳과 한글',
  '한글과 English와 12345가 섞인 줄',
  '가',
  '힣',
  '앙아',
  '강아',
  '각아',
  '간아',
  '갇아',
  '갈아',
  '감아',
  '갑아',
  '갓아',
  '갔아',
  '갖아',
  '갗아',
  '갘아',
  '같아',
  '갚아',
  '갛아',
  '갂아',
  '갃아',
  '갅아',
  '갆아',
  '갉아',
  '갊아',
  '갋아',
  '갌아',
  '갍아',
  '갎아',
  '갏아',
  '값아',
  // Compatibility jamo / conjoining jamo / unassigned block edge cases
  'ㅋㅋㅋ 너무 웃겨',
  'ㅎㅎㅎ 반가워',
  'ㄱㄴㄷㄹ',
  'ㅏㅓㅗㅜ',
  '\u1100\u1161',
  '\ud7a4'
];

// ============================================================================
// Synthetic mixed-script lines (64 lines tested against ALL THREE converters)
// ============================================================================
const MIXED_LINES: string[] = [
  '東京と北京と서울を巡る旅',
  'Hello 世界 こんにちは 안녕하세요 Привет',
  '桜🌸 花瓣✨ 벚꽃🎵',
  '音乐と音楽と음악は国境を越える',
  '2026年 12月 15日 / Tokyo · Shanghai · Seoul',
  'コーヒー / 咖啡 / 커피 한 잔',
  '愛してる 我爱你 사랑해 I love you',
  'さようなら 再见 안녕히 가세요 Goodbye',
  'ありがとう 谢谢 감사합니다 Thank you',
  'おはよう 早上好 좋은 아침 Good morning',
  'おやすみ 晚安 잘 자 Good night',
  'Starlight 星光 星屑 별빛 Звездный свет',
  'Rain 雨 あめ 비 Дождь',
  'Moon 月 つき 달 Луна',
  'Dream 梦 ゆめ 꿈 Мечта',
  'Sky 空 天空 하늘 Небо',
  'Ocean 海 大海 바다 Море',
  'Wind 風 风 바람 Ветер',
  'Snow 雪 ゆき 눈 Снег',
  'Fire 火 ひ 불 Огонь',
  'Time 時間 时间 시간 Время',
  'Heart 心 こころ 마음 Сердце',
  'Voice 声 声音 목소리 Голос',
  'Song 歌 歌曲 노래 Песня',
  'Night 夜 夜晚 밤 Ночь',
  'Morning 朝 早晨 아침 Утро',
  'Spring 春 はる 봄 Весна',
  'Summer 夏 なつ 여름 Лето',
  'Autumn 秋 あき 가을 Осень',
  'Winter 冬 ふゆ 겨울 Зима',
  '「東京」与『서울』和 (New York)',
  'ｺｰﾋｰ + 咖啡 + 커피 = ☕',
  '１２３ + 一二三 + 하나둘셋 + 123',
  '♪ la la la ♪ ららら ♪ 啦啦啦 ♪ 라라라 ♪',
  'Привет мир! 今日は晴れ、天气真好、날씨 좋다!',
  '日本語の文の中に中文词语と한국어 단어를 넣다',
  '中文句子里混着ひらがな和カタカナ还有한글',
  '한국어 문장 속에 漢字와 ひらがな와 English',
  'Baby 君と 你和 너와 together forever!',
  'OH! すごい! 太棒了! 대박! Круто!',
  'A , B . C ? D ! E ; ( F )',
  'あ , い . う ? え ! お ; ( か )',
  '你 , 好 . 吗 ? 嗯 ! 呢 ; ( 啊 )',
  '가 , 나 . 다 ? 라 ! 마 ; ( 바 )',
  '一二三四五 / 壱弐参 / 하나 둘 셋',
  '音楽(music) / 音乐(music) / 음악(music)',
  '不客气 / どういたしまして / 천만에요',
  '行ってきます / 我出门了 / 다녀오겠습니다',
  'ただいま / 我回来了 / 다녀왔습니다',
  'いただきます / 开动了 / 잘 먹겠습니다',
  '新宿 -> 浦东 -> 강남 (Express #7)',
  '舊漢字與繁體字와 新字体の比較',
  '半角ｶﾀｶﾅと全角カタカナと简体字と한글',
  '   ',
  '',
  '♪',
  '1234567890',
  'Привет, это только кириллица!',
  'Only plain English lyrics here.',
  'Été à Paris, über die Brücke, mañana',
  '🌸🎵✨🌙⭐❤️🔥❄️',
  '𠀋𠀌 CJK Extension B test',
  '人々 々 繰り返す 叠字',
  'ㅋㅋㅋ 笑笑笑 www'
];

// All 11,172 Hangul syllables (U+AC00..=U+D7A3), chunked into 112 lines of 100 syllables
const ALL_HANGUL_CHUNKS: string[] = [];
for (let cp = 0xac00; cp <= 0xd7a3; cp += 100) {
  let chunk = '';
  const end = Math.min(cp + 100, 0xd7a4);
  for (let c = cp; c < end; c += 1) {
    chunk += String.fromCodePoint(c);
  }
  ALL_HANGUL_CHUNKS.push(chunk);
}

// All 28 jongseong x 19 choseong sound-change pairs (532 pairs).
// First syllable uses choseong 0 (ㄱ), jungseong 0 (ㅏ), jongseong t in 0..27.
// Second syllable uses choseong l in 0..18, jungseong 0 (ㅏ), jongseong 0 (none).
const ALL_HANGUL_PAIRS: string[] = [];
for (let t = 0; t < 28; t += 1) {
  const first = String.fromCodePoint(0xac00 + t);
  for (let l = 0; l < 19; l += 1) {
    const second = String.fromCodePoint(0xac00 + l * 588);
    ALL_HANGUL_PAIRS.push(first + second);
  }
}

async function main() {
  const dictPath = join(process.cwd(), 'apps', 'desktop', 'node_modules', '@sglkc', 'kuromoji', 'dict') + '\\';

  // Raw kuromoji tokenizer for token-level inspection
  const tokenizer = await new Promise<kuromoji.Tokenizer<kuromoji.IpadicFeatures>>((resolve, reject) => {
    kuromoji.builder({ dicPath: dictPath }).build((err, t) => {
      if (err) reject(err);
      else resolve(t);
    });
  });

  // Kuroshiro with KuromojiAnalyzer, matching romanizeLyrics.ts
  const kuroshiro = new Kuroshiro();
  await kuroshiro.init(new KuromojiAnalyzer({ dictPath }));

  const analyzeJapanese = async (line: string) => {
    const hasConvertible = hasJapaneseConvertible(line);
    const rawTokens = line.trim() === '' ? [] : tokenizer.tokenize(line);
    const tokens = rawTokens.map((t) => [
      t.surface_form,
      t.pos ?? '',
      t.reading ?? null,
      t.pronunciation ?? null
    ]);
    const kana = await kuroshiro.convert(line, { to: 'katakana', mode: 'spaced' });
    const romajiRaw =
      ' ' + toRomaji(kana, { customRomajiMapping: ROMAJI }) + ' ';
    const output = cleanSpacing(romajiRaw);
    return { input: line, hasConvertible, tokens, kana, output };
  };

  const japanese = [];
  for (const line of JAPANESE_LINES) {
    japanese.push(await analyzeJapanese(line));
  }

  const chinese = CHINESE_LINES.map((line) => ({
    input: line,
    detectLanguage: detectChinese.detect(line).language,
    hasConvertible: hasPinyinConvertible(line),
    output: convertPinyinText(line)
  }));

  const korean = KOREAN_LINES.map((line) => ({
    input: line,
    hasConvertible: hasRomajaConvertible(line),
    result: convertRomajaText(line)
  }));

  const hangulSyllableChunks = ALL_HANGUL_CHUNKS.map((chunk) => ({
    input: chunk,
    output: romajaRomanize(chunk)
  }));

  const hangulTransitionPairs = ALL_HANGUL_PAIRS.map((pair) => ({
    input: pair,
    output: romajaRomanize(pair)
  }));

  const mixed = [];
  for (const line of MIXED_LINES) {
    mixed.push({
      input: line,
      japanese: await analyzeJapanese(line),
      chinese: {
        detectLanguage: detectChinese.detect(line).language,
        hasConvertible: hasPinyinConvertible(line),
        output: convertPinyinText(line)
      },
      korean: {
        hasConvertible: hasRomajaConvertible(line),
        result: convertRomajaText(line)
      }
    });
  }

  const convertJaLine = async (str: string) => {
    const kana = await kuroshiro.convert(str, { to: 'katakana', mode: 'spaced' });
    const convertedText =
      ' ' + toRomaji(kana, { customRomajiMapping: ROMAJI }) + ' ';
    return cleanSpacing(convertedText);
  };

  // Lines nobody would write, for what nobody thought of: pieces put together at random, always the
  // same (mulberry32). Only the final texts, the cases above tell the steps apart.
  const PIECES = [
    ...'あいうえおかがきくけこさしすせそただちっつてとなにぬねのはばぱひふへほまみむめもゃやゅゆょよらりるれろわをんゔぁぃぅぇぉ',
    ...'アイウエオカガキクケコサシスセソタチッツテトナニヌネノハヒフヘホマミムメモャヤュユョヨラリルレロワヲンヴァィゥェォーヶヵ・',
    ...'日本語人生夜空星光花火海風雨雪月愛心夢声歌時間今明昨行来見言思知会一二三十百千万了不々〆長重行楽好生上下大小中国学校東京',
    ...'这个说们爱你没还让给过着地得的發聽見樂',
    ...'가각안녕하세요사랑해값닭않ㅋㅏᄀ',
    ...'abcXYZ019 -\'".,!?;:()[]{}、。「」『』（）！？～〜…―♪★☆♡①ⅣαβЖя%&/ｱｲｶﾞＡｂ１　\t',
    '🌸', '🎵', '𠮷', '𩸽', '❤️', '👩‍🚀', '\u0301', '\u3099', '  ', ' ', '\u200b', '\u00a0',
    'です', 'ます', 'った', 'しよう', '行こう', 'ている', 'きゃ', 'ッチ', 'んあ', 'ティー', 'ヴァ', 'という'
  ];
  let seed = 20261215;
  const random = () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const randomLines = [];
  for (let i = 0; i < 3000; i += 1) {
    const length = 1 + Math.floor(random() * 14);
    // Half of the lines stay within a stretch of neighbouring pieces, so that words appear.
    const from = Math.floor(random() * PIECES.length);
    const near = random() < 0.5;
    let line = '';
    for (let j = 0; j < length; j += 1) {
      const at = near ? (from + Math.floor(random() * 40)) % PIECES.length : Math.floor(random() * PIECES.length);
      line += PIECES[at];
    }
    randomLines.push({
      input: line,
      japanese: await convertJaLine(line),
      chinese: convertPinyinText(line),
      chineseConvertible: hasPinyinConvertible(line),
      korean: convertRomajaText(line)
    });
  }

  // End-to-end romanizeLyrics workflow on full SongLyrics objects (matching
  // apps/desktop/src/platform/core/lyrics/romanizeLyrics.ts line-for-line).
  const runRomanizeWorkflowCase = async (
    name: string,
    stored: { text: string; source: string; synced: boolean } | null
  ) => {
    const messages: { messageCode: string }[] = [];
    let cached: SongLyrics | undefined = stored
      ? {
          title: 'Romanize Track',
          source: stored.source === 'lrclib' ? 'LRCLIB' : 'IN_SONG_LYRICS',
          lyricsType: stored.synced
            ? parseLyrics(stored.text).parsedLyrics.some((l) => typeof l.originalText !== 'string')
              ? 'ENHANCED_SYNCED'
              : 'SYNCED'
            : 'UN_SYNCED',
          lyrics: parseLyrics(stored.text),
          isOfflineLyricsAvailable: true
        }
      : undefined;

    if (!cached) {
      return { name, stored, messages, result: null, cachedAfter: null };
    }

    const { parsedLyrics } = cached.lyrics;
    const lines = parsedLyrics.map((l) => l.originalText);
    const convertedLyrics: string[][] = [];
    for (let i = 0; i < lines.length; i += 1) {
      const line = lines[i];
      if (typeof line === 'string') {
        if (!hasJapaneseConvertible(line)) convertedLyrics.push([]);
        else convertedLyrics.push([await convertJaLine(line)]);
      } else {
        const convertedSyncedWords: string[] = [];
        let convertedWordsCount = 0;
        for (let j = 0; j < line.length; j += 1) {
          const word = line[j];
          if (!hasJapaneseConvertible(word.text)) convertedSyncedWords.push(word.text.trim());
          else {
            convertedSyncedWords.push(await convertJaLine(word.text));
            convertedWordsCount += 1;
          }
        }
        if (convertedWordsCount > 0) convertedLyrics.push(convertedSyncedWords);
        else convertedLyrics.push([]);
      }
    }

    for (let i = 0; i < parsedLyrics.length; i += 1) {
      const lyric = parsedLyrics[i];
      const convertedLyric = convertedLyrics.at(i);
      if (!convertedLyric || convertedLyric.length === 0) {
        lyric.romanizedText = '';
        continue;
      }
      if (lyric.isEnhancedSynced) {
        const words = lyric.originalText as SyncedLyricsLineWord[];
        lyric.romanizedText = words.map((orig, j) => ({
          text: convertedLyric[j].trim().replaceAll('\n', ''),
          start: orig.start,
          end: orig.end,
          unparsedText: orig.unparsedText
        }));
      } else {
        const convertedText = convertedLyric[0].trim();
        if (convertedText !== INSTRUMENTAL_LYRIC_IDENTIFIER) {
          lyric.romanizedText = convertedText.replaceAll('\n', '');
        }
      }
    }
    cached.lyrics.isRomanized = true;
    cached.lyrics.parsedLyrics = parsedLyrics;
    messages.push({ messageCode: 'LYRICS_CONVERT_SUCCESS' });

    const snap = JSON.parse(JSON.stringify(cached));
    return { name, stored, messages, result: snap, cachedAfter: snap };
  };

  const romanizeWorkflow = [
    await runRomanizeWorkflowCase('empty_cache', null),
    await runRomanizeWorkflowCase('synced_mixed_ja_en_instrumental', {
      text: '[00:01.00]光の中へ走ろう\n[00:03.00]Only English line\n[00:05.00]♪\n[00:07.00]今夜は Dance with me 「東京」!',
      source: 'lrclib',
      synced: true
    }),
    await runRomanizeWorkflowCase('enhanced_synced_mixed_and_none', {
      text: '[00:01.00]<00:01.00> 桜 <00:01.50> breeze <00:02.00> 舞い落ちる\n[00:04.00]<00:04.00> pure <00:04.50> english',
      source: 'lrclib',
      synced: true
    }),
    await runRomanizeWorkflowCase('unsynced_japanese', {
      text: '明日の扉を開けよう\nずっと待っていた',
      source: 'user',
      synced: false
    })
  ];

  const payload = {
    generatedFrom: '3.0.6-stable (synthetic original corpora)',
    counts: {
      japanese: japanese.length,
      chinese: chinese.length,
      korean: korean.length,
      hangulSyllables: 11172,
      hangulTransitionPairs: hangulTransitionPairs.length,
      mixed: mixed.length,
      random: randomLines.length,
      romanizeWorkflow: romanizeWorkflow.length
    },
    japanese,
    chinese,
    korean,
    hangulSyllableChunks,
    hangulTransitionPairs,
    mixed,
    random: randomLines,
    romanizeWorkflow
  };

  process.stdout.write(JSON.stringify(payload));
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
