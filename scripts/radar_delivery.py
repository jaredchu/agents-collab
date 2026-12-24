"""Bounded Radar change summaries, verified channel and persistent at-most-once delivery."""
import hashlib
import http.client
import json
import os
from pathlib import Path
import re
import sqlite3
import stat

import radar
from radar_sources import require

CHANNEL = 'AgentsCollabRadar'
BOT = 'agents_collab_bot'
LABEL = {'freehand': 'Freehand', 'codex': 'Codex', 'claude': 'Claude Code',
         'agy': 'Antigravity', 'grok': 'Grok Build'}
LINK = 'https://agents-collab.com/radar/'


def summary(data, catalog, facts):
    """Only public IDs, version triples and numeric fact fingerprints. Never include remote prose."""
    versions = {}
    for key, channels in radar.CHANNELS.items():
        for channel in channels:
            name = LABEL[key] + (' ' + channel if key == 'claude' else '')
            value = data['agents'][key]['releases'][channel]['version']
            require(len(radar.version(value)) < 24)
            versions[name] = value
    ids = {k: v['ids'] for k, v in catalog['agents'].items()}
    api = {}
    for mid, item in facts.items():
        if item['api']:
            api[mid] = {k: hashlib.sha256(str(item['api'][k]).encode()).hexdigest()
                        for k in ('price', 'context', 'output', 'inputs')}
    scores = {mid: item['benchmarks'] for mid, item in facts.items()}
    digest = hashlib.sha256(json.dumps(scores, sort_keys=True).encode()).hexdigest()
    return dict(versions=versions, ids=ids, api=api, scores=digest)


# Legacy receipts predate external score notices. Anchor them to the unchanged
# public launch scores, not to the first future observation (which could differ).
INITIAL_SCORES = '23c376bd3b7aabac052ea768ecc35fc925d83f8e0ed5030aad3c674e545727bd'


def message(old, new):
    lines = []
    for name, val in new['versions'].items():
        previous = old['versions'][name]
        if previous != val:
            lines.append(f'{name}: {radar.version(previous)} → {radar.version(val)}')
    for key, ids in new['ids'].items():
        added = sorted(set(ids) - set(old['ids'][key]))
        if added:
            lines.append(f'{LABEL[key]} · observed: ' + ', '.join(added))
    for mid, api in new['api'].items():
        diff = [k for k, value in api.items() if old['api'].get(mid, {}).get(k) != value]
        if diff:
            require(re.fullmatch(r'[a-z0-9.-]{1,55}', mid))
            lines.append(f'{mid} · API: ' + ', '.join(diff))
    if new.get('scores', INITIAL_SCORES) != old.get('scores', INITIAL_SCORES):
        lines.append('External coding benchmarks updated · see sources and test conditions')
    if not lines:
        return None
    text = 'Agents Radar · Changes since the last update\n\n' + '\n'.join(lines) + '\n\n' + LINK
    require(len(text) < 3600)
    return text


def secure_read(path):
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)) as f:
        st = os.fstat(f.fileno())
        require(stat.S_ISREG(st.st_mode) and st.st_uid == os.getuid() and st.st_nlink == 1
                and stat.S_IMODE(st.st_mode) == 0o600 and st.st_size < 1000000)
        return f.read()


def administrators(admins, bot_id):
    require(len(admins) == 2 and sum(a['status'] == 'creator' for a in admins) == 1 and
            sum(a['status'] == 'administrator' and a['user']['id'] == bot_id for a in admins) == 1)


def channel(credentials, pin):
    keys = {}
    for line in secure_read(credentials).splitlines():
        m = re.fullmatch(r'\s*(?:export )?(AG_TELE_[A-Z_]+)\s*=\s*(.*?)\s*', line)
        if m:
            require(m[1] not in keys)
            keys[m[1]] = m[2].strip('"\'')
    token = keys['AG_TELE_BOT_TOKEN']
    require(re.fullmatch(r'[0-9]+:[a-zA-Z0-9_-]{30,60}', token))
    require(keys['AG_TELE_BOT_ID'].lstrip('@').lower() == BOT)
    require(keys['AG_TELE_CHANNEL_ID'].lstrip('@').lower() == CHANNEL.lower())

    def api(method, **values):
        conn = http.client.HTTPSConnection('api.telegram.org', timeout=12)
        try:
            conn.request('POST', '/bot' + token + '/' + method, json.dumps(values).encode(),
                         {'Content-Type': 'application/json'})
            res = conn.getresponse()
            require(res.status == 200)
            body = json.loads(res.read(250000))
            require(body['ok'] is True)
            return body['result']
        finally:
            conn.close()

    me = api('getMe')
    require(me['is_bot'] and me['username'].lower() == BOT and str(me['id']) == token.split(':')[0])
    require(not api('getWebhookInfo')['url'])
    chat = api('getChat', chat_id='@' + CHANNEL)
    cid = chat['id']
    require(cid < 0 and chat['type'] == 'channel' and chat['username'].lower() == CHANNEL.lower()
            and chat['title'] == 'Agents Radar' and not chat.get('linked_chat_id'))
    require(hashlib.sha256(str(cid).encode()).hexdigest() == secure_read(pin))
    rights = api('getChatMember', chat_id=cid, user_id=me['id'])
    require(rights['user']['id'] == me['id'] and rights['status'] == 'administrator'
            and rights['can_post_messages'] and not rights.get('can_promote_members'))
    admins = api('getChatAdministrators', chat_id=cid, return_bots=True)
    administrators(admins, me['id'])

    def send(text):
        msg = api('sendMessage', chat_id=cid, text=text, link_preview_options={'is_disabled': True})
        require(msg['text'] == text and msg['chat']['id'] == cid and msg['message_id'] > 0
                and msg['sender_chat']['id'] == cid and not msg.get('author_signature'))
        return msg['message_id']
    return send


def initialize(path, baseline):
    # Explicit setup only: losing a ledger must never silently reset delivery.
    with Path(path).open('xb'):
        pass
    db = sqlite3.connect(path)
    with db:
        db.execute('CREATE TABLE sent(id INTEGER PRIMARY KEY, state TEXT NOT NULL, revision TEXT UNIQUE, receipt INTEGER)')
        db.execute('INSERT INTO sent(state, revision, receipt) VALUES (?, ?, 0)', (json.dumps(baseline), 'baseline'))
    db.close()


def deliver(path, revision, new, prepare, verify):
    require(path.is_file() and not path.is_symlink())
    db = sqlite3.connect(path.as_uri() + '?mode=rw', uri=True)
    try:
        db.execute('PRAGMA synchronous=FULL')
        db.execute('BEGIN IMMEDIATE')
        state, receipt = db.execute('SELECT state, receipt FROM sent ORDER BY id DESC LIMIT 1').fetchone()
        require(receipt is not None)
        text = message(json.loads(state), new)
        if not text:
            return 'unchanged'
        send = prepare()
        verify()
        db.execute('INSERT INTO sent(state, revision) VALUES (?, ?)', (json.dumps(new), revision))
        db.commit()  # A crash from here through final commit requires operator reconciliation.
        receipt = send(text)
        require(type(receipt) is int and receipt > 0)
        db.execute('UPDATE sent SET receipt=? WHERE revision=?', (receipt, revision))
        db.commit()
        return 'https://t.me/' + CHANNEL + '/' + str(receipt)
    finally:
        db.close()
