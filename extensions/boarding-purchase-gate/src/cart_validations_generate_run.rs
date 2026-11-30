use super::schema;
use shopify_function::prelude::*;
use shopify_function::Result;

/// 乗船中かどうか(ダミー)。
/// 本来は JWT から判定した結果を渡す想定だが、Function は JWT を読めないため定数で代用している。
/// `false` にして再ビルドすると「乗船中でない」ケースを再現できる。
const IS_ON_BOARD: bool = false;

/// カートへの追加(とチェックアウト)を拒否する理由。判定順に並べている。
#[derive(Debug, PartialEq, Eq)]
enum DenyReason {
    NotOnBoard,
    NotAuthenticated,
    NotConcierge,
}

impl DenyReason {
    fn message(&self) -> &'static str {
        match self {
            DenyReason::NotOnBoard => "乗船中のお客様のみご購入いただけます。",
            DenyReason::NotAuthenticated => "ご購入にはログインが必要です。",
            DenyReason::NotConcierge => "コンシェルジュ会員のお客様のみご購入いただけます。",
        }
    }
}

/// 乗船中 → ログイン → コンシェルジュ の順に確認し、最初に満たさなかった条件を返す。
/// すべて満たしていれば `None`(購入可)。
fn deny_reason(is_on_board: bool, is_authenticated: bool, is_concierge: bool) -> Option<DenyReason> {
    if !is_on_board {
        Some(DenyReason::NotOnBoard)
    } else if !is_authenticated {
        Some(DenyReason::NotAuthenticated)
    } else if !is_concierge {
        Some(DenyReason::NotConcierge)
    } else {
        None
    }
}

#[shopify_function]
fn cart_validations_generate_run(
    input: schema::cart_validations_generate_run::Input,
) -> Result<schema::CartValidationsGenerateRunResult> {
    // buyerIdentity / customer / メタフィールドのどれかが無ければ「条件を満たさない」(fail-closed)。
    let buyer_identity = input.cart().buyer_identity();
    let is_authenticated = buyer_identity.is_some_and(|b| *b.is_authenticated());
    let is_concierge = buyer_identity
        .and_then(|b| b.customer())
        .and_then(|c| c.metafield())
        .is_some_and(|m| m.value() == "true");

    // 検証用ログ(実機確認が済んだら、入力クエリの buyerJourney とあわせて削除する)。
    log!(
        "[gate-check] step={:?} isAuthenticated={} customer={} isConcierge={}",
        input.buyer_journey().step(),
        is_authenticated,
        buyer_identity.is_some_and(|b| b.customer().is_some()),
        is_concierge
    );

    let errors = deny_reason(IS_ON_BOARD, is_authenticated, is_concierge)
        .map(|reason| {
            vec![schema::ValidationError {
                message: reason.message().to_owned(),
                target: "$.cart".to_owned(),
            }]
        })
        .unwrap_or_default();

    let operation = schema::ValidationAddOperation { errors };

    Ok(schema::CartValidationsGenerateRunResult {
        operations: vec![schema::Operation::ValidationAdd(operation)],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_only_when_all_three_conditions_hold() {
        assert_eq!(deny_reason(true, true, true), None);
    }

    #[test]
    fn not_on_board_is_denied_first_regardless_of_other_conditions() {
        for is_authenticated in [true, false] {
            for is_concierge in [true, false] {
                assert_eq!(
                    deny_reason(false, is_authenticated, is_concierge),
                    Some(DenyReason::NotOnBoard)
                );
            }
        }
    }

    #[test]
    fn not_authenticated_is_denied_before_concierge_check() {
        assert_eq!(deny_reason(true, false, true), Some(DenyReason::NotAuthenticated));
        assert_eq!(deny_reason(true, false, false), Some(DenyReason::NotAuthenticated));
    }

    #[test]
    fn authenticated_non_concierge_is_denied() {
        assert_eq!(deny_reason(true, true, false), Some(DenyReason::NotConcierge));
    }
}
