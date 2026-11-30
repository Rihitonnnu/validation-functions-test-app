# boarding-purchase-gate(乗船中・ログイン・コンシェルジュの3条件で購入を制限)

次の **3 条件をすべて満たす買い手だけ**がカートに商品を追加・購入でき、それ以外はエラーで止める Validation Function です。「カート追加を Function で制限できるか」を確かめる検証用の実装です。

- 種別: Cart and Checkout Validation Function
- ターゲット: `cart.validations.generate.run`
- API バージョン: `2026-10`
- 言語 / ランタイム: Rust → WebAssembly
- 場所: [`extensions/boarding-purchase-gate/`](../extensions/boarding-purchase-gate)

---

## 1. 仕様

| # | 条件 | 判定の元データ |
| --- | --- | --- |
| 1 | 乗船中である | **ダミー**: Rust の定数 `IS_ON_BOARD`(本来は JWT 由来) |
| 2 | EC アカウントにログインしている | `cart.buyerIdentity.isAuthenticated` が `true` |
| 3 | コンシェルジュ顧客である | 顧客メタフィールド `custom.is_concierge`(boolean)が `true` |

判定は **乗船中 → ログイン → コンシェルジュ** の順に行い、最初に満たさなかった条件のエラーを 1 件だけ返します(`target: "$.cart"`)。

| 状態 | 結果 | メッセージ |
| --- | --- | --- |
| 3 条件すべて満たす | 許可(`errors: []`) | — |
| 乗船中でない | ブロック | 乗船中のお客様のみご購入いただけます。 |
| 未ログイン(`buyerIdentity` が null も含む) | ブロック | ご購入にはログインが必要です。 |
| ログイン済みだがコンシェルジュでない | ブロック | コンシェルジュ会員のお客様のみご購入いただけます。 |

**fail-closed**: `buyerIdentity` / `customer` / メタフィールドのどれかが無い・値が `"true"` 以外のときは「条件を満たさない」扱いでブロックします。

`buyerJourney.step` では絞っていません。カート操作(`CART_INTERACTION`)でもチェックアウトでも同じ判定が走るため、カート追加とチェックアウト進行の両方を止めます。

## 2. ダミー値(乗船中フラグ)について

Function は純粋関数で、JWT・ネットワーク・現在時刻を読めません。そのため「JWT から判定した乗船状況」は [`cart_validations_generate_run.rs`](../extensions/boarding-purchase-gate/src/cart_validations_generate_run.rs) の定数 `IS_ON_BOARD` で代用しています。切り替えるには値を変えて再ビルドします。

本番で乗船状況を Function に渡す場合の候補は、ストアフロントがカート属性(cart attribute)に書き込み、入力クエリで読む方法です。**ただしカート属性はクライアントが書き換えられるため、信頼境界としては使えません**(改ざんされても Function は見分けられない)。サーバー側で署名検証した結果を、顧客メタフィールドなど買い手が書き換えられない場所に保存する設計が必要です。

## 3. ファイル構成

```
extensions/boarding-purchase-gate/
├── shopify.extension.toml
├── Cargo.toml
├── schema.graphql                            # 2026-10 版(cart-quantity-limit からコピー)
├── src/
│   ├── main.rs
│   ├── cart_validations_generate_run.graphql # 入力クエリ(isAuthenticated と custom.is_concierge)
│   └── cart_validations_generate_run.rs      # 判定ロジック(deny_reason)+ 単体テスト
└── tests/
    ├── default.test.js
    └── fixtures/                             # 6 ケース
```

入力クエリ:

```graphql
query Input {
  cart {
    buyerIdentity {
      isAuthenticated
      customer {
        metafield(namespace: "custom", key: "is_concierge") { value }
      }
    }
  }
}
```

## 4. テスト

```bash
cd extensions/boarding-purchase-gate
cargo test        # 判定ロジックの単体テスト(IS_ON_BOARD=false の分岐もここで担保)
npx vitest run    # fixture による統合テスト(IS_ON_BOARD=true 前提)
```

| fixture | 期待 |
| --- | --- |
| `all-conditions-met-is-allowed` | エラーなし |
| `guest-is-denied-login-required` | ログイン要求 |
| `buyer-identity-null-is-denied-login-required` | ログイン要求 |
| `authenticated-non-concierge-is-denied` | コンシェルジュ限定 |
| `authenticated-metafield-unset-is-denied` | コンシェルジュ限定 |
| `authenticated-customer-null-is-denied` | コンシェルジュ限定 |

`IS_ON_BOARD` は定数なので、「乗船中でない」ケースは fixture では再現できません(単体テストで確認)。

## 5. 有効化と実機検証の手順

1. 顧客メタフィールド定義 `custom.is_concierge`(型 boolean、対象 Customer)を作成し、テスト顧客に `true` / `false` を設定する。
2. `npm run dev` を起動し、`validationCreate`(`functionHandle: "boarding-purchase-gate"`, `enable: true`, `blockOnFailure: true`)で有効化する。
3. テーマの商品ページで「カートに追加」を試す。

| パターン | 期待 |
| --- | --- |
| 未ログイン | 追加不可(ログイン要求) |
| ログイン済み・一般顧客 | 追加不可(コンシェルジュ限定) |
| ログイン済み・コンシェルジュ | 追加可 |
| `IS_ON_BOARD=false` に変えて再ビルド(コンシェルジュで) | 追加不可(乗船中のみ) |

4. 補助確認: Storefront API の `cartLinesAdd` で `userErrors[].code = VALIDATION_CUSTOM` が返ること、テーマの AJAX 追加時にエラーが表示されるか(追加されてしまわないか)。

## 6. 検証状況

- [x] 単体テスト 4 件、fixture 6 件がパス(判定を壊すと該当 fixture が失敗することを確認)
- [ ] **開発ストアでの実機確認は未実施**。特に次の 2 点が未確認:
  1. Online Store テーマの add-to-cart で、実際に追加がブロック/エラー表示されるか(公式ドキュメント上、Storefront API の `cartLinesAdd` は `VALIDATION_CUSTOM` の userErrors を返すとされている)。
  2. ログイン済みの実カートで、`CART_INTERACTION` 時点に `isAuthenticated=true` と `customer` のメタフィールドが取れるか(未ログインで `false` になることは `cart-quantity-limit` のログで確認済み)。
- テーマ側でカート追加が止まらない場合は、Function で止まるのはチェックアウトのみになるため、テーマ(Liquid/JS)でのボタン制御による補完が必要。
