import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
import kb_lint


def field(name, type_='uint32_t', ptr=0, array=False, level='L2'):
    return {'name': name, 'type': type_, 'ptr': ptr, 'array': array, 'level': level}


def struct(*fields, size=None, size_level=None):
    return {'fields': list(fields), 'size': size, 'size_level': size_level}


def agree(kind, *items):
    return [{'kind': kind, 'item': i, 'verdict': 'agree'} for i in items]


class ArraySizeWarnings(unittest.TestCase):
    def structs(self, **entry):
        return {'List': struct(field('items_begin', 'Entry', ptr=1), field('rows', 'Row', array=True),
                               field('other', 'Single', ptr=1)),
                'Entry': struct(field('a'), **entry), 'Row': struct(field('a'), size=8, size_level='L2'),
                'Single': struct(field('a'))}

    VERIFY = agree('field', 'List.items_begin', 'List.rows', 'List.other', 'Entry.a', 'Row.a', 'Single.a')

    def flagged(self, structs, verify):
        return [w.split(':')[0] for w in kb_lint.array_size_warnings(structs, verify)]

    def test_stepped_structs_need_a_confirmed_size(self):
        self.assertEqual(self.flagged(self.structs(), self.VERIFY), ['structs/Entry.h', 'structs/Row.h'])

    def test_a_size_with_an_agree_row_is_confirmed(self):
        structs = self.structs(size=0x10, size_level='L2')
        self.assertEqual(self.flagged(structs, self.VERIFY + agree('struct', 'Entry', 'Row')), [])

    def test_a_struct_with_no_exported_field_is_not_flagged(self):
        verify = [r for r in self.VERIFY if r['item'] not in ('Entry.a', 'Row.a')]
        self.assertEqual(self.flagged(self.structs(), verify), [])


if __name__ == '__main__':
    unittest.main()
