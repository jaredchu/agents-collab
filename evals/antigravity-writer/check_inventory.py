"""Summarize explicit inventory arrays from one offline diagnostic scope.

Pass only declarations from the same source, session, configuration and phase.
Never pass a model's answer as protocol evidence. No classification attests
permissions or tool execution. Names are compared but not emitted.
"""
from collections.abc import Mapping


FIELDS = {
    'tools': ('tools', 'availableTools'),
    'skills': ('skills', 'availableSkills'),
    'servers': ('mcpServers',),
    'commands': ('availableCommands',),
}


def _names(value):
    if not isinstance(value, list):
        return None
    names = set()
    for item in value:
        name = item.get('name') if isinstance(item, Mapping) else item
        if not isinstance(name, str) or not name.strip() or name in names:
            return None
        names.add(name)
    return frozenset(names)


def summarize(declarations):
    """Compare direct fields, ignoring absent keys. Conflicts outrank invalid values."""
    if isinstance(declarations, (Mapping, str, bytes)):
        raise ValueError('Expected a sequence of declaration objects')
    seen = {key: set() for key in FIELDS}
    invalid = set()
    for obj in declarations:
        if not isinstance(obj, Mapping):
            raise ValueError('Expected a declaration object')
        for key, aliases in FIELDS.items():
            for alias in aliases:
                if alias not in obj:
                    continue
                names = _names(obj[alias])
                if names is None:
                    invalid.add(key)
                else:
                    seen[key].add(names)
    result = {}
    for key, sets in seen.items():
        if len(sets) > 1:
            result[key] = 'conflicting'
        elif key in invalid:
            result[key] = 'invalid'
        elif not sets:
            result[key] = 'unreported'
        elif frozenset() in sets:
            result[key] = 'empty'
        else:
            result[key] = 'populated'
    return result
