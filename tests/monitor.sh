#!/usr/bin/bash
# Isolate all writes from real hardware and user configuration.
set -eu
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
export XDG_CONFIG_HOME=$temp PATH="$temp:$PATH"
mkdir "$temp/xeneonlinux"
echo '{"profiles":[[72,51,3,150,128,138,11],[22,50,2,150,128,138,4],null]}' > "$temp/xeneonlinux/settings.json"
cat > "$temp/ddcutil" <<'PY'
#!/usr/bin/python3
import json,sys,os
args=sys.argv[1:]
assert args[:5]==['--mfg','CRX','--model','XENEON EDGE','-t']
file=os.environ['XDG_CONFIG_HOME']+'/state'
data=json.load(open(file)) if os.path.exists(file) else dict(zip('10 12 87 16 18 1A 14 D6'.split(),[95,50,2,151,127,139,11,1]))
if 'setvcp' in args:
    key,val=args[-2:]
    if key=='04' and val=='01':
        data=dict(zip('10 12 87 16 18 1A 14 D6'.split(),[95,50,2,151,127,139,11,1]))
    else:
        data[key]=2 if key=='D6' and val=='04' else int(val)
    json.dump(data,open(file,'w'))
else:
    for key in args[6:]:
        print('VCP',key,'SNC x%02x'%data[key] if key in ('D6','14') else 'C %d 255'%data[key])
PY
chmod +x "$temp/ddcutil"
bin=target/debug/xeneonlinux
"$bin" day | grep 'Brightness 72.*150, 128, 138'
"$bin" night | grep 'Brightness 22.*Preset 4'
"$bin" toggle | grep Standby
"$bin" game true
"$bin" status | grep Standby
"$bin" on | grep On
"$bin" game true
"$bin" status | grep On
if "$bin" gaming; then exit 1; fi
"$bin" reset | grep -F 'Brightness 95 • Contrast 50 • Sharpness 2 • RGB [151, 127, 139] • Preset 11'
