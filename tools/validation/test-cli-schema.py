"""Validate public JSON Schema with Draft 2020-12 and shared Rust fixtures."""
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
API = ROOT / 'crates/luciddesk-api'
# Prefer the active environment over a local cache built for another Python version.
sys.path.append(str(ROOT / 'target/cli-validation-deps'))
from jsonschema import Draft202012Validator


def fixtures(commands, operations, plans):
    base = dict(instance_id='instance', state_version='1', inventory_version='2', topology_token='3')

    def request(command, **fields):
        return dict(protocol_version=1, request_id='fixture', command=command, **fields)

    def preview(ops):
        return request('plan.preview', plan=dict(protocol_version=1, base=base, operations=ops))

    for op in operations:
        yield preview([op]), True
        yield preview([dict(op, unexpected=True)]), False
        yield preview([dict(op, op='unsupported')]), False
    for command in commands:
        if command == 'plan.preview':
            yield preview([operations[0]]), True
        elif command == 'plan.apply':
            yield request(command, token='token'), True
        elif command in ('pane.get', 'folder.get', 'search.get', 'request.get'):
            yield request(command, id='1'), True
        else:
            yield request(command), True

    for page, valid in [
        ({'limit': 0}, True), ({'limit': 500}, True), ({'cursor': 'saved'}, True),
        ({'limit': 0, 'cursor': 'saved'}, False), ({'limit': 501}, False),
        ({'cursor': ''}, False), ({}, False), ({'extra': 1}, False),
    ]:
        yield request('search.get', id='1', search_page=page), valid
    yield request('folder.get', id='1', search_page={'limit': 1}), False

    for page, valid in [
        ({'limit': 25}, True), ({'cursor': 'saved'}, True),
        ({'limit': 25, 'cursor': 'saved'}, True), ({}, False),
        ({'limit': 0}, False), ({'limit': 501}, False), ({'cursor': ''}, False),
        ({'cursor': 'x' * 129}, False), ({'extra': 1}, False),
    ]:
        yield request('folder.get', id='1', folder_page=page), valid
    yield request('organize.preview', folder_page={'limit': 25}), False

    for valid, ops in plans:
        yield dict(preview(ops), request_id='case'), valid
    for size, valid in [(43, True), (128, True), (129, False)]:
        opaque = '测' * size
        yield dict(request('status'), request_id=opaque), valid
        yield dict(request('request.get', id=opaque), request_id='q'), valid
        yield dict(request('plan.apply', token=opaque), request_id='a'), valid
    for ok in (True, False):
        for error in (None, dict(code='BUSY', message='busy', retryable=True)):
            response = dict(protocol_version=1, request_id='example', ok=ok,
                            context=None, data=None, error=error)
            yield response, ok == (error is None)


def main():
    schema = json.loads((API / 'protocol.schema.json').read_text(encoding='utf-8'))
    Draft202012Validator.check_schema(schema)
    validator = Draft202012Validator(schema)
    commands = schema['$defs']['request']['properties']['command']['enum']
    directory = API / 'tests/fixtures'
    operations = json.loads((directory / 'operations.json').read_text(encoding='utf-8'))
    plans = json.loads((directory / 'plan-cases.json').read_text(encoding='utf-8'))
    if not commands or not operations or not plans:
        raise ValueError('Missing CLI commands or plan fixtures')
    for count, (payload, valid) in enumerate(fixtures(commands, operations, plans), 1):
        if valid:
            validator.validate(payload)
        elif validator.is_valid(payload):
            raise ValueError(f'Fixture {count} was unexpectedly accepted: {payload}')
    print(f'Passed {count} schema fixtures across {len(operations)} operations')


if __name__ == '__main__':
    main()
