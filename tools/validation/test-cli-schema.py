"""Validate public JSON Schema with Draft 2020-12 and shared Rust fixtures.
Use the active Python environment, or install test-only dependencies in target/cli-validation-deps.
"""
import copy
import json
from pathlib import Path
import sys
ROOT = Path(__file__).resolve().parents[2]
# A local cache can contain native extensions built for another Python version.
sys.path.append(str(ROOT / 'target/cli-validation-deps'))
from jsonschema import Draft202012Validator
schema = json.loads((ROOT / 'crates/luciddesk-api/protocol.schema.json').read_text(encoding='utf-8'))
Draft202012Validator.check_schema(schema)
validator = Draft202012Validator(schema)
operations = json.loads((ROOT / 'crates/luciddesk-api/tests/fixtures/operations.json').read_text(encoding='utf-8'))
base = dict(instance_id='instance',state_version='1',inventory_version='2',topology_token='3')
count = 0
for op in operations:
    request = dict(protocol_version=1,request_id='fixture',command='plan.preview',plan=dict(protocol_version=1,base=base,operations=[op]))
    validator.validate(request)
    invalid = copy.deepcopy(request)
    invalid['plan']['operations'][0]['unexpected'] = True
    assert not validator.is_valid(invalid), op
    invalid = copy.deepcopy(request)
    invalid['plan']['operations'][0]['op'] = 'unsupported'
    assert not validator.is_valid(invalid), op
    count += 3
for command in schema['$defs']['request']['properties']['command']['enum']:
    request = dict(protocol_version=1, request_id='fixture', command=command)
    if command in ['pane.get','folder.get','search.get','request.get']: request['id']='1'
    if command == 'plan.apply': request['token']='token'
    if command == 'plan.preview': request['plan']=dict(protocol_version=1,base=base,operations=[operations[0]])
    validator.validate(request)
    count += 1
search_request = dict(protocol_version=1, request_id='fixture', command='search.get', id='1')
for page, valid in [({'limit': 0}, True), ({'limit': 500}, True), ({'cursor': 'saved'}, True),
                    ({'limit': 0, 'cursor': 'saved'}, False), ({'limit': 501}, False),
                    ({'cursor': ''}, False), ({}, False), ({'extra': 1}, False)]:
    assert validator.is_valid(dict(search_request, search_page=page)) == valid, page
    count += 1
assert not validator.is_valid(dict(search_request, command='folder.get', search_page={'limit': 1}))
count += 1
folder_request = dict(protocol_version=1, request_id='fixture', command='folder.get', id='1')
for page, valid in [({'limit': 25}, True), ({'cursor': 'saved'}, True),
                    ({'limit': 25, 'cursor': 'saved'}, True), ({}, False),
                    ({'limit': 0}, False), ({'limit': 501}, False), ({'cursor': ''}, False),
                    ({'cursor': 'x' * 129}, False), ({'extra': 1}, False)]:
    assert validator.is_valid(dict(folder_request, folder_page=page)) == valid, page
    count += 1
assert not validator.is_valid(dict(protocol_version=1, request_id='fixture',
                                   command='organize.preview', folder_page={'limit': 25}))
count += 1
cases = json.loads((ROOT / 'crates/luciddesk-api/tests/fixtures/plan-cases.json').read_text(encoding='utf-8'))
for valid, ops in cases:
    plan = dict(protocol_version=1, base=base, operations=ops)
    assert validator.is_valid(dict(protocol_version=1, request_id='case',
                                   command='plan.preview', plan=plan)) == valid, ops
    count += 1
for size, valid in [(43, True), (128, True), (129, False)]:
    opaque = '测' * size
    for payload in [dict(command='status', request_id=opaque),
                    dict(command='request.get', request_id='q', id=opaque),
                    dict(command='plan.apply', request_id='a', token=opaque)]:
        assert validator.is_valid(dict(protocol_version=1, **payload)) == valid
        count += 1
for ok in [True, False]:
    for error in [None, dict(code='BUSY', message='busy', retryable=True)]:
        response = dict(protocol_version=1, request_id='example', ok=ok,
                        context=None, data=None, error=error)
        assert validator.is_valid(response) == (ok == (error is None))
        count += 1
print(f'Passed {count} schema fixtures across {len(operations)} operations')
