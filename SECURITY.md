# Security

untpose reads models, recordings and key files that may come from strangers. A file that makes it crash, use memory without end, write outside of the folder of `untpose mcp <folder>` or overwrite its own input is a security bug.

Please report it privately: [Security, Report a vulnerability](https://github.com/ART1KZ/untpose/security/advisories/new). You will get an answer within a week.

What it does on your computer: it reads the files you name, writes the files you name (`look` without a second name writes `look.png` beside you), and keeps measured bodies and answers of the motion brain in the temporary folder. `untpose brain get` puts the motion brain into `~/.untpose`. It goes to the network only for `untpose brain get` and `--brain host:port`. It sends nothing anywhere.
