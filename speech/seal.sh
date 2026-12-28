#!/bin/bash
# TEMPORARY. Prints a result so that only the person who asked for it can read it.
# usage: seal.sh <name> <file>...
set -e
name=$1; shift; t=$(mktemp -d)
tar czf "$t/r.tgz" "$@"
openssl rand -hex 32 > "$t/k"
openssl enc -aes-256-cbc -pbkdf2 -salt -in "$t/r.tgz" -out "$t/r.enc" -pass "file:$t/k"
openssl pkeyutl -encrypt -pubin -inkey "$(dirname "$0")/pub.pem" -in "$t/k" -out "$t/k.enc" -pkeyopt rsa_padding_mode:oaep
base64 -i "$t/k.enc" | tr -d '\n' | sed "s/^/KEY $name /"; echo
base64 -i "$t/r.enc" | tr -d '\n' | fold -w 4000 | sed "s/^/PART $name /"; echo
rm -r "$t"
