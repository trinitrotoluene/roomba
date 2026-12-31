// `node scripts/fake-api/approve.mjs <address>`: does what the browser of a player does who clicks "Approve" on the fake API's
// page. For `pnpm shots:app`, which has no browser.
import { request } from "node:http";

const { origin, hash } = new URL(process.argv[2]);
const [challenge, port] = hash.slice(1).split(".");
const approved = await fetch(`${origin}/overlay/approve?challenge=${challenge}`, {
  method: "POST",
});
const body = `code=${(await approved.json()).code}`;
const headers = {
  origin,
  "content-type": "application/x-www-form-urlencoded",
  "content-length": body.length,
};
request(`http://127.0.0.1:${port}/${challenge}`, { method: "POST", headers }, (answer) => {
  console.log(`the browser goes to ${answer.headers.location ?? answer.statusCode}`);
  answer.resume();
}).end(body);
