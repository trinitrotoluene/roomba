import type { AccountView } from "../bindings/AccountView";
import { signIn, signOut } from "../ipc";
import { useCommand } from "../shared/useCommand";
import { Problem } from "./Row";
import styles from "./Settings.module.css";

export function Account({ account }: { account: AccountView }) {
  const [run, error] = useCommand();
  const problem = error ?? problemOf(account);
  return (
    <>
      <div className={styles.row}>
        <span className={styles.name}>{nameOf(account)}</span>
        {account.state === "signedIn" && (
          <button type="button" className={styles.button} onClick={() => run(signOut)}>
            Sign out
          </button>
        )}
        {(account.state === "signedOut" || account.state === "signingIn") && (
          <button
            type="button"
            className={styles.button}
            disabled={account.state === "signingIn" && account.exchanging}
            onClick={() => run(signIn)}
          >
            Sign in
          </button>
        )}
      </div>
      <Problem text={problem} />
    </>
  );
}

function nameOf(account: AccountView): string {
  switch (account.state) {
    case "signedOut":
      return "Signed out";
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
