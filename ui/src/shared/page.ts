// What every page of ours begins with: our look, and its errors in the log.
import { reportProblem, toUiError } from "../ipc";
import "./tokens.css";

window.addEventListener("error", (event) => {
  reportProblem(`${event.message} (${event.filename}:${event.lineno})`);
});
window.addEventListener("unhandledrejection", (event) => {
  reportProblem(`Unhandled: ${toUiError(event.reason).message}`);
});
document.addEventListener("securitypolicyviolation", (event) => {
  reportProblem(`Refused by the CSP: ${event.violatedDirective} ${event.blockedURI}`);
});
