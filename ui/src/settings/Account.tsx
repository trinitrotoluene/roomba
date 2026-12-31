import type { AccountView } from "../bindings/AccountView";
import { signIn, signOut } from "../ipc";
import { useCommand } from "../shared/useCommand";
import { Problem, Row } from "./Row";
import styles from "./Settings.module.css";

export function Account({ account }: { account: AccountView }) {
  const [run, error] = useCommand();
  const problem = error ?? problemOf(account);
  const button = (title: string, command: () => Promise<void>) => (
    <button type="button" className={styles.button} onClick={() => run(command)}>
      {title}
    </button>
  );
  const byHand = account.state === "approving" ? account.address : null;
  return (
    <>
      <div className={styles.row}>
        <span className={styles.name}>{nameOf(account)}</span>
        {account.state === "signedIn" && button("Sign out", signOut)}
        {account.state === "signedOut" && button("Sign in", signIn)}
        {account.state === "approving" && (
          <span className={styles.beside}>
            {button(byHand === null ? "Open the page again" : "Try again", signIn)}
            {button("Cancel", signOut)}
          </span>
        )}
        {account.state === "signingIn" && button("Cancel", signOut)}
      </div>
      {byHand !== null && (
        <Row label="Open this address yourself">
          <span className={styles.address}>{byHand}</span>
        </Row>
      )}
      <Problem text={problem} />
    </>
  );
}

function nameOf(account: AccountView): string {
  switch (account.state) {
    case "signedOut":
      return "Signed out";
    case "approving":
      return account.address === null ? "Approve it in your browser" : "Couldn't open your browser";
    case "signingIn":
      return "Signing in";
    case "signedIn":
      return account.name ?? "Signed in";
  }
}

function problemOf(account: AccountView): string | null {
  if (account.state === "signedOut") return account.reason;
  if (account.state === "signedIn" && !account.saved) {
    return "Your sign-in couldn't be saved. You'll be asked again next time.";
  }
  return null;
}
