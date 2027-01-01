# Open it from another computer or phone

The page listens on 127.0.0.1 and asks for no password there. To use it from elsewhere, pick one:

**Through SSH**, with nothing to set up. Leave this running and open `http://127.0.0.1:7480/` on the computer you typed
it on:

```
ssh -N -L 7480:127.0.0.1:7480 you@the-machine  # leak-gate: allow placeholder user and host
```

Use the same port on both sides: the page answers only requests addressed to its own port on `127.0.0.1` or
`localhost`, so `-L 9000:127.0.0.1:7480` is refused.

**On the network, with a page password.** Start with an address to listen on (`0.0.0.0` is every address of the
machine):

```
workroom start --host 0.0.0.0
```

The first time, there is no password yet, so it prints a one-time setup link:

```
  no page password yet: open this link once, in the browser you will use, to choose one
  (it works until it is used or Workroom stops; only this terminal shows it):
  http://192.0.2.20:7480/#setup=3f9c...
```

Open it on your phone or laptop, choose a password, and that browser is signed in. Every other browser then gets a
sign-in page; your own browser on the machine still does not. `workroom password set` chooses or changes it from the
terminal instead, `workroom password clear` removes it and signs every browser out, and `workroom password status` says
whether one is set. `workroom config set host 0.0.0.0` keeps the address for every start. The password is kept as a
hash in `page-password`, beside the settings file, and a new one has at least 15 characters (a shorter one from before works
until it is changed). `page-account`, beside it, says whose it is: yours, the person who runs the computer. There is one
account for now, and no way to add another. When either file is damaged or cannot be read, nobody signs in and the page
says why; your own browser on the machine goes on. When `page-account` alone is missing, the password is yours again. When it
is missing and the database is new too, nothing says who you were: you get a new id, and browsers that were signed in must
sign in again. When another data folder was started with the same settings first, the password is its person's, and yours
says so and lets nobody in from elsewhere: delete `page-account`, and the password is yours. A
sign-in is kept with whose it is, when it began and was last used, and the kind of device ("Chrome on Windows"), never what the
browser said of itself. A sign-in ends after a week in which nobody used the page in
that browser (opened it, or pressed, typed or scrolled in it; a tab only left open does not count), and at the latest
90 days after signing in. It outlives a restart of Workroom (an update or a deploy): `page-sessions`, beside it, keeps a
SHA-256 of each session's token, never the token itself. Setting or clearing the password signs every browser out. A
page that is open when its sign-in ends asks for the password again and then goes on where it was.

Settings, **Signing in** shows where you are signed in, and signs out any one of these browsers or all but the one you are
looking from. You change the password there too, from any browser that is signed in and on the machine itself: it asks for
the one of now, also on the machine. Every other browser is then signed out, and the one you changed it in stays signed in.

Who has forgotten the password chooses a new one in the terminal, with `workroom password set`, or from any browser that
reaches the page, with a backup code. You make that code beforehand in Settings, Signing in, with the password of now: 25
letters and digits, shown once, to write down or keep in a password manager. "Use a backup code" on the sign-in page takes the
code and a new password; every other browser is signed out, and you get a new code. There is one code at a time, and it
holds only for the password it was made under: a password changed on the page brings a new code, one set or cleared in the
terminal ends it. `workroom password status` says whether there is one. A hash of it alone is kept, in `page-backup-code`
beside the password.

Wrong passwords are counted for each address they come from: five in a minute or 30 in an hour, and that address
waits; 300 an hour from all addresses together, and every sign-in waits. The password of now, asked for when you change it,
and a backup code are counted with them. Until a browser has signed in, a request may
carry at most 16 KB, and the page serves at most 256 connections at once. Behind a proxy every browser comes from the
proxy's address, so they share one count.

The sign-in is checked against the rules of [Latchwise](https://github.com/Ait0u5hi/latchwise) (a project of its own)
on every pull request (`crates/workroom/tests/sign_in_rules.rs`). What differs from its rules, and is known (the top of
`crates/signin/src/lib.rs` has the same list):

- Wrong guesses are limited for each address they come from, with a total for all addresses beside it. The rules count
  them for the whole app (SI-7).
- A password is taken as it was typed. The rules bring it to one Unicode form first (SI-5); an older Workroom would then
  refuse the same password.
- A signed-in person's request may carry 12 MB, because people attach files. The rules say 2 MB (SI-12).
- A change sent with `Sec-Fetch-Site: none` is taken, and so is one from the page's own address over plain HTTP when the
  page is served over HTTPS. The rules refuse both (SI-12).
- A wrong password, setup code or backup code is not written to the record. The rules want failures there too (SI-22).
- There is one backup code at a time. The rules speak of several (SI-19); using one means choosing a new password, which
  replaces the code anyway.
- Left out for now: roles (SI-21), and deleting an account or exporting a person's data from the
  page (SI-23). A person marked as removed is let in no more, and their sign-ins end.

**HTTPS, served by Workroom itself.** A page that listens beyond this machine is served over HTTPS on the same port
(`https.serve`: `auto`, the default, `on` or `off`). Browsers give the microphone and the clipboard only to a secure
page, and a password sent over plain HTTP can be read by anyone on the network. Plain HTTP still answers your own
browser on the machine at `127.0.0.1`; from anywhere else it is sent on to the HTTPS address.

The certificate is signed by a local authority Workroom makes the first time, kept in `https/` beside the settings file
(its key readable by you alone). It covers `localhost`, the machine's host name and `NAME.local`, and its addresses;
add the names your router or DNS gives it with `workroom config set https.names workroom.lan`. Each device trusts the
authority once: open `http://ADDRESS:7480/https` on it, download the authority's certificate, and follow the steps for
that device there (iPhone and iPad, Android, Windows, Mac, Linux and Firefox). Check that the SHA-256 the device shows
is the one `workroom start` printed. The certificate for the machine is signed again by itself when a name changes or
fewer than 30 days are left; the authority stays, so devices need not trust it again.

To use a certificate of your own instead, such as one your company's authority signed or one from Let's Encrypt, give
it as PEM files: `workroom config set https.cert /path/to/fullchain.pem` and `workroom config set https.key
/path/to/key.pem`. These settings apply from the next start and are set only from the terminal.

**Or behind what you already use**: a reverse proxy (Caddy, nginx, a load balancer) or a VPN such as Tailscale. A
page that listens on `127.0.0.1` alone serves plain HTTP unless `https.serve` is `on`, which is what a proxy on the same
machine wants. Behind a proxy:

- Point it at `http://127.0.0.1:7480` and pass the browser's `Host` header on. Every request through it needs a
  sign-in, even from you: the proxy cannot vouch for who is asking. Where it names itself as the host instead
  (`127.0.0.1:7480`), Workroom knows a request that was passed on by the headers a proxy adds (`Forwarded`,
  `X-Forwarded-...`, `X-Real-IP`, `Via`): one that adds none and does not pass the `Host` on can't be told from a
  browser of yours on this computer, so don't use such a one.
- Send `X-Forwarded-Proto: https` when the browser came over HTTPS, so the session cookie is marked `Secure`.
- Do not buffer `/api/events`, the page's live stream (nginx: `proxy_buffering off`).

Single sign-on, if you want it, goes in the proxy too (oauth2-proxy, Cloudflare Access and the like), in front of the
page password.
