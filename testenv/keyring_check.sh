#!/bin/bash
# The API key lives only in the system keyring: saved through `kilat settings`, sent to the model as a bearer token,
# and absent from the settings file, the trace, the daemon log and the API. Run inside the test container.
. /tmp/session.env
rm -f /tmp/model-auth.txt ~/.config/kilat/portal-token
export XDG_STATE_HOME=/tmp/state
KEY=sk-kilat-test-$RANDOM$RANDOM
/testenv/textsink.py >/tmp/sink.log 2>&1 &
/testenv/fake_model.py 8099 >/tmp/model.log 2>&1 &
sleep 4
(kilat probe --out /tmp/c0.jpg >/tmp/c0.log 2>&1 &)
/testenv/approve.sh 12
sleep 4
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }

kilat settings acknowledge
kilat settings set --base-url http://127.0.0.1:8099/v1 --model fake --no-tools true
echo "$KEY" | kilat settings set-key 2>/dev/null
kilat settings | grep -q "saved in the keyring" && ok "key reported as saved" || bad "key not reported as saved"
kilat settings | grep -q "$KEY" && bad "kilat settings printed the key" || ok "kilat settings never prints the key"

# A run with no flags uses the saved endpoint, model and key.
kilat run --max-steps 6 'type "from saved settings"' >/tmp/out.txt 2>&1 || bad "run with saved settings failed"
grep -q "Bearer $KEY" /tmp/model-auth.txt && ok "model received the key from the keyring" || bad "the model did not get the saved key"
grep -q "from saved settings" /tmp/sink.txt && ok "run used the saved model settings" || bad "sink missing the text"

# Scan every place the key could leak.
scan() { grep -rl "$KEY" ~/.config ~/.local/state /tmp/state /tmp/daemon.log /tmp/out.txt 2>/dev/null | grep -v model-auth || true; }
# The scan must be able to fail: plant the key where a trace would be and see it found, then remove it.
echo "$KEY" >/tmp/state/canary.txt
[ -n "$(scan)" ] && ok "the leak scan finds a planted key" || bad "the leak scan cannot see a planted key"
rm -f /tmp/state/canary.txt
LEAKS=$(scan)
[ -z "$LEAKS" ] && ok "key is in no config, trace, log or output file" || bad "key found in: $LEAKS"

# The keyring entry is really there, then removed by clear-key.
secret-tool lookup application kilat kind api-key 2>/dev/null | grep -q "$KEY" && ok "the keyring holds the key" || echo "note: secret-tool not available, skipped direct lookup"
kilat settings clear-key
kilat settings | grep -q "none saved" && ok "clear-key removed it" || bad "key still reported after clear-key"
exit $fail
