//! The GraphQL texts we send: the site's own, byte for byte. The server may refuse any other.

pub struct Document {
    pub name: &'static str,
    pub text: &'static str,
}

macro_rules! documents {
    ($($constant:ident = $name:literal;)*) => {
        $(pub const $constant: Document = Document {
            name: $name,
            text: include_str!(concat!("../../../../contract/documents/", $name, ".graphql")),
        };)*
    };
}

documents! {
    EXCHANGE = "ExchangeOverlayCode";
    REFRESH = "RefreshAccessToken";
    END = "EndSession";
    LINKED_ACCOUNTS = "GetMyLinkedAccounts";
    RUNNING_GATHERING = "GetMyRunningGathering";
    GATHERING = "GetMyGathering";
    START_GATHERING = "StartGathering";
    KEEP_GATHERING = "KeepGathering";
    STOP_GATHERING = "StopGathering";
    ORDERS = "GetMyOrders";
    BUY_ORDERS = "GetMyBuyOrders";
    ALERT_EVENTS = "GetMyAlertEvents";
    CATALOGUE = "GetSearchCatalogue";
    CREATE_PLAN = "CreateSavedCraftPlan";
    UPDATE_PLAN = "UpdateSavedCraftPlan";
    DELETE_PLAN = "DeleteSavedCraftPlan";
}
