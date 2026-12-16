"""Offline inventory evidence controls; no provider or guest required."""
import unittest

from check_inventory import summarize


class InventoryTests(unittest.TestCase):
    def test_absent_is_not_empty(self):
        for rows in ([], [{}], [{'tool_calls': 0, 'skills_used': []}]):
            self.assertEqual(set(summarize(rows).values()), {'unreported'})

    def test_explicit_empty_is_category_specific(self):
        expected = {'tools': ('tools', 'availableTools'), 'skills': ('skills', 'availableSkills'),
                    'servers': ('mcpServers',), 'commands': ('availableCommands',)}
        for key, aliases in expected.items():
            for alias in aliases:
                with self.subTest(alias=alias):
                    values = summarize([{}, {alias: []}, {}])
                    self.assertEqual(values.pop(key), 'empty')
                    self.assertEqual(set(values.values()), {'unreported'})

    def test_populated_and_reordered(self):
        rows = [{'availableTools': [{'name': 'alpha'}, {'name': 'beta'}]},
                {'tools': ['beta', 'alpha']}]
        self.assertEqual(summarize(rows)['tools'], 'populated')

    def test_conflicting_reports_never_use_last_value(self):
        for a, b in (([], ['manage_task']), (['alpha'], ['beta'])):
            for rows in ([{'tools': a}, {'tools': b}], [{'tools': b}, {'tools': a}],
                         [{'tools': a, 'availableTools': b}],
                         [{'tools': a}, {'tools': None}, {'tools': b}]):
                self.assertEqual(summarize(rows)['tools'], 'conflicting')

    def test_malformed_never_confirms_empty(self):
        for value in (None, {}, False, '', [None], [' '], [{}], [{'name': 3}], ['x', 'x']):
            with self.subTest(value=value):
                self.assertEqual(summarize([{'skills': []}, {'skills': value}])['skills'], 'invalid')
        for rows in ([None], {}, '', b''):
            with self.assertRaises(ValueError):
                summarize(rows)

    def test_commands_self_report_and_actions_are_not_declarations(self):
        rows = [{'availableCommands': [{'name': 'example'}]},
                {'model_report': {'tools': ['manage_task'], 'skills': None}},
                {'sessionUpdate': 'agent_message_chunk', 'content': {'text': 'tools: []'}},
                {'observed_tool_calls': 0, 'request': {'mcpServers': []}}]
        self.assertEqual(summarize(rows), {'commands': 'populated', 'tools': 'unreported',
                                           'skills': 'unreported', 'servers': 'unreported'})

    def test_action_status_does_not_change_declarations(self):
        for status in ('completed', 'failed', 'denied'):
            rows = [{'sessionUpdate': 'tool_call_update', 'name': 'example', 'status': status}]
            self.assertEqual(summarize(rows)['tools'], 'unreported')
            self.assertEqual(summarize(rows + [{'tools': ['example']}])['tools'], 'populated')
