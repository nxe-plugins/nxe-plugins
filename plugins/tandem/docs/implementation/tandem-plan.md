# Tandem 計画 — Basic の 2 段ボーカルコンプ

> 2026-12-02 に計画。シリーズの中の位置は
> [`series-plan.md`](../../../../docs/implementation/series-plan.md)。
> 窓の見本はキャンバス「NXE シリーズ UI 案」の Comp AD1。

## 決めたこと

1. **Basic の 7 本目**（2026-12-02、ユーザーの選択）。声にもミックスにも使える
   実用品として出す。Articulate は声の解析を使う深い道具で、コンプそのものは
   その外に置く前提になっている。Pro の Impulse は自分の音を持たない道具で、
   方式の色を選ぶコンプはそこに入らない
2. **2 段を直列につなぐ**。既定は段 1 が FET、段 2 が Opto。各段にオン・オフと
   Mix（原音との混ぜ具合）を持つ。「2 つを軽くかける」は直列で足り、強く
   潰したものを薄く混ぜる使い方は段の Mix で作れるので、並列のモードは持たない
3. **方式は 5 つ**: Opto、FET、VCA、Vari-Mu、Clean。2 段とも全部から選べ、
   同じ方式を重ねてもよい。段の順番を入れ替えるボタンは持たない（方式を
   入れ替えれば同じになる）。窓に出すのは方式の名前だけで、機種名は出さない
4. **段のつまみは方式で変える**（2026-12-02、ユーザーの選択）。Threshold と
   Ratio は常に先頭の同じ位置に置き、その後ろを方式で入れ替える

   | 方式 | つまみ |
   |---|---|
   | Opto | Threshold、Ratio、Tail、Mix |
   | FET | Threshold、Ratio、Attack、Release、Drive、Mix |
   | VCA | Threshold、Ratio、Attack、Release、Knee、Mix |
   | Vari-Mu | Threshold、Ratio（最小の比率）、Release、Warmth、Mix |
   | Clean | Threshold、Ratio、Attack、Release、Knee、Mix |

   - truce のパラメーターは宣言したときに決まり、名前も隠すフラグも実行中には
     変えられない。なのでパラメーターは全方式分を持ち、**その方式で使わない
     パラメーターは DSP が読まない**。窓から消えたつまみがオートメーションで
     動いても音は変わらない
   - 方式を切り替えても値は書き換えない。方式に合った組み合わせは
     プリセットが出す
   - 方式の持ち味は値の解釈で出す。Opto の戻りは入力の大きさと長さで変わり、
     強くかけたあとほど遅い（Tail はその尾の長さ）。Vari-Mu は入力が上がるほど
     比率が上がる。VCA と Clean は値どおりに動く
5. **全体のつまみ**: SC HPF（検出側だけのハイパス、2 段で共有）、Output、
   Auto Gain（既定オン、削った分を戻す）、Mix（0 で入力とビット一致）、
   Lookahead。Input は置かない（Threshold を下げるのと同じになる）。
   ディエッサーは入れない
6. **遅延は既定で 0**。Lookahead をオンにすると約 2 ms 先を見て、その分を
   ホストに報告する。遅延が変わるのはこのスイッチだけで、方式の切り替えでは
   変わらない。CLAP では Pumice の Quality と同じく再起動を頼む
   （`patches/truce-clap`）
7. **歪みを足すのは FET の Drive と Vari-Mu の Warmth だけ**。この 2 つの方式の
   段は `nxe_audio::oversample` の 2 倍で回し、**段の Mix はその中で混ぜる**
   （最小位相のフィルターが高域の位相をずらすので、外で混ぜると Mix < 100 % で
   打ち消し合う。`nonlinear-core` と同じ理由）。Opto、VCA、Clean は
   オーバーサンプリングしない
8. **L と R は 1 つの検出でまとめてかける**。モノラルはモノラルのまま。
   外部サイドチェインは v1 に入れない（前例が無く、3 形式でホストからの
   見え方が違う。`REQ-GLU-020` と同じ判断）
9. **窓は Basic の H4 左版のまま、主図と下の列を 2 列でそろえる**（Comp AD1、
   2026-12-02、ユーザーの選択）。左の列が段 1、右の列が段 2 で、上の主図に
   その段のメーター、真下に方式の切り替えとつまみを置く。主図の境目に流れの
   矢印。IN と OUT のメーターは右端に縦長の列で全体の高さに置く。
   サイドバーは全体のつまみと、2 段を合わせた GR を主題の数字にする。
   メーターは方式ごとに変える

   | 方式 | 主図のメーター |
   |---|---|
   | Opto、Vari-Mu | VU の針の GR メーター |
   | FET | 段ランプの GR と、GR の履歴（ピークを残す） |
   | VCA、Clean | 伝達曲線と、今の入力の位置を示す点 |

10. **付属プリセットは 7 つ**。名前と方式の組み合わせだけ決め、値は仮で、
    耳で決める（`TDM-8`）

    | プリセット | 段 1 → 段 2 |
    |---|---|
    | Catch & Smooth（既定） | FET → Opto |
    | Gentle Level | Opto → Opto |
    | Upfront | FET → VCA |
    | Thick | Vari-Mu → Opto |
    | Tight | FET → FET |
    | Parallel Smash | FET（強め、段の Mix 30 %）→ Opto |
    | Transparent | Clean → Clean |

11. **エンジンは Kit と共有する**（`plugins/kit/dynamics-core`）。
    `resonance-core` が Colour の Kit とフラッグシップを兼ねているのと同じ形
12. **Kit は方式ごとに 1 本**（Clean は色が無いので Kit にしない）

    | Kit | 方式 | 図 |
    |---|---|---|
    | Lull | Opto | VU の針の GR メーター |
    | Bite | FET | 段ランプの GR と履歴 |
    | Glue | VCA | 伝達曲線と今の位置 |
    | Swell | Vari-Mu | VU の針の GR メーター |

    - 左の帯は `BASIC KIT`、差し色は Tandem と同じ（`Palette::BASIC_KIT`）。
      Basic から切り出す最初の Kit
    - 図の右端に、4 本とも同じ縦の GR メーターを置く
    - つまみは 3 つずつ。何にするかは `TDM-3` で決める
    - 付属プリセットは 3〜4 個ずつで、値は Tandem の各段から取る
    - Opto と Vari-Mu の VU の針は、`design-system.md` の「Peek だけの例外」を
      広げたもの
13. **Lull と Bite を Tandem より先に出す**。この製品の勝負は、Opto が Opto らしく、
    FET が FET らしく聞こえるかにある。そこを、つまみの少ない Kit で先に耳と
    実機で確かめる。声の定番が FET → Opto なので、この 2 つが固まれば Tandem の
    既定の音も固まる。Glue と Swell は Tandem と一緒に出す
14. **Vocal Glue は取り込まない**。Vocal Glue はボーカルバスを 1 つの声群に聞かせる
    5 段の道具で、コンプはその 1 段にすぎない。製品名が暫定なので、
    「Glue」は VCA の Kit に使い、Vocal Glue には作るときに別の名前を付ける
15. **差し色は OKLCH の色相 266（藍寄りのペリウィンクル）**（2026-12-02、ユーザーの
    選択）。`Palette::TANDEM` を `Palette::ALL` に足し、Kit は同じ色の
    `Palette::BASIC_KIT`。そのために家族の色相の間隔を 40° から 33° に縮めた。
    40° では色相の輪が埋まっていて、残る隙間は 76° 前後の琥珀だけだったが、
    その `deep` の段は茶色になり、ユーザーが選ばなかった。266 は Air から 33°、
    Velour から 34° 離れる。この色相は `bright` と `accent` の明るさで sRGB に
    入りきらないので、その 2 段だけ彩度を家族より少し下げてある（`theme.rs`）

## 出荷後に変えられないもの

| | Tandem | Lull | Bite | Glue | Swell |
|---|---|---|---|---|---|
| 名前（`truce.toml`） | `Tandem` | `Lull` | `Bite` | `Glue` | `Swell` |
| `bundle_id` | `tandem` | `lull` | `bite` | `glue` | `swell` |
| AU `fourcc` | 未定 | 未定 | 未定 | 未定 | 未定 |
| パラメーターのフィールド | `TDM-5` で決める | `TDM-3` で決める | `TDM-3` で決める | `TDM-6` で決める | `TDM-6` で決める |
| 版 | 1.0.0 | 1.0.0 | 1.0.0 | 1.0.0 | 1.0.0 |

**名前の商標と既存製品との重なりはまだ調べていない。** 出す前に確かめる。

リリースは Tandem が `series.toml` の `[basic]`、4 本の Kit が `[kit]`
（10 本から 14 本になり、家族で分ける 15 本にはまだ届かない）。

## 単位

| ID | 単位 | 依存 | 状態 |
|---|---|---|---|
| TDM-1 | `dynamics-core`: 5 つの方式、検出（L と R のリンク、SC HPF）、Auto Gain、Lookahead、FET と Vari-Mu の 2 倍オーバーサンプリング | — | 🟡 |
| TDM-2 | Kit の図の部品と `Palette::BASIC_KIT`。VU の針の GR メーター、段ランプ、縦の GR メーター | — | ✅ #62。`nxe_egui::reduction`、伝達曲線は `nxe_egui::transfer` に移して今の入力の点を足した |
| TDM-3 | Lull と Bite のプラグイン（宣言、図、付属プリセット） | TDM-1, TDM-2 | ⬜ |
| TDM-4 | Lull と Bite を `kit` の beta で出す | TDM-3 | ⬜ |
| TDM-5 | Tandem のプラグイン（宣言、AD1 の窓、付属プリセット 7 つ） | TDM-1, TDM-2, TDM-4 | ⬜ |
| TDM-6 | Glue と Swell のプラグイン | TDM-1, TDM-2 | ⬜ |
| TDM-7 | Tandem を `basic` の beta、Glue と Swell を `kit` の beta で出す | TDM-5, TDM-6 | ⬜ |
| TDM-8 | 付属プリセットの値を耳で決める（Tandem と 4 本の Kit） | TDM-5, TDM-6 | ❓ **耳が要る** |
