import unittest

from tools import language_packs as packs


def row(key, **cells):
    result = [key] + [f"{key} {i}" for i in range(1, 9)]
    for index, value in cells.items():
        result[int(index[1:])] = value
    return result


class LanguagePackTests(unittest.TestCase):
    def test_catalog_copies_must_match(self):
        good = [row("A"), row("B")]
        self.assertEqual(packs.catalog_errors(good, good), [])
        self.assertTrue(packs.catalog_errors(good, [row("A"), row("B", c3="changed")]))
        self.assertTrue(packs.catalog_errors(good, [row("A"), row("A"), row("B")]))
        self.assertTrue(packs.catalog_errors(good, [row("A"), row("B")[:8]]))
        self.assertTrue(packs.catalog_errors(good, good[::-1]))

    def test_translation_keeps_arguments_lines_and_outer_spaces(self):
        key = "%ls: %u%% of {0}\n{1} "
        ok = lambda text: packs.pack_errors("xx", [[key, text]], {key})
        self.assertEqual(ok("%ls: {1} %u%%\n{0} "), [])
        for text in ("%d: %u%% {0}\n{1} ", "%u%% %ls {0}\n{1} ", "%ls: %u {0}\n{1} ",
                     "%ls: %u%% {0}\n{0} ", "%ls: %u%% {0} {1} ", "%ls: %u%% {0}\n{1}"):
            self.assertTrue(ok(text), text)

    def test_pack_rejects_unknown_repeated_and_empty_entries(self):
        known = {"A", "B", "Help.X"}
        self.assertEqual(packs.pack_errors("xx", [["A", "a"], ["Help.X", "Long {0}"]], known), [])
        for pack in ([["C", "c"]], [["A", "a"], ["A", "b"]], [["B", "b"], ["A", "a"]], [["A", ""]], [["A"]]):
            self.assertTrue(packs.pack_errors("xx", pack, known), pack)

    def test_base_catalog_rejects_broken_translations_even_in_matching_copies(self):
        for bad in ["missing", "USB {0}\x00", "{0}", "USB {1}"]:
            table = [row("USB {0}", c3=bad)]
            self.assertTrue(packs.catalog_errors(table, table), bad)

    def test_escapes_are_decoded_like_the_sources(self):
        self.assertEqual(packs.rows(r'    ("a\n\"b\"\\", "c"),', '("'), [['a\n"b"\\', "c"]])

    def test_repository_catalogs_pass(self):
        errors, status = packs.check(packs.ROOT)
        self.assertEqual(errors, [])
        self.assertTrue(status)


if __name__ == "__main__":
    unittest.main()
