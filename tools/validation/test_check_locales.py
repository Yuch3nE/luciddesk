"""Regression checks for Fluent catalogs and Rust message references."""
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
import runpy
from tempfile import TemporaryDirectory
import unittest


validator = runpy.run_path(str(Path(__file__).with_name("check-locales.py")))


class CatalogChecks(unittest.TestCase):
    def check(self, source, overrides=None):
        raw = {lang: (overrides or {}).get(lang, source).splitlines() for lang in validator["LANGUAGES"]}
        output = StringIO()
        with redirect_stdout(output):
            validator["check_catalogs"]("app", raw)
        return output.getvalue()

    def test_header_blank_lines_and_orphan_comments(self):
        source = "# Header\n  \n# Label\nlabel = OK\n"
        self.assertEqual(self.check(source), "")
        for tail in ("# Detached\n", "# Detached\n  \nother = OK\n"):
            with self.assertRaisesRegex(ValueError, "orphan comment"):
                self.check(source + tail)

    def test_line_alignment(self):
        source = "# Hint\nfirst = A\n\nsecond = B\n"
        for other, reason in [
            ("first = A\n\nsecond = B\n", "line count"),
            ("\nfirst = A\n# Hint\nsecond = B\n", "comment/blank/key position"),
            ("# Hint\nsecond = B\n\nfirst = A\n", "key position"),
        ]:
            with self.assertRaisesRegex(ValueError, reason):
                self.check(source, {"ja-JP": other})

    def test_variable_order_and_counts_ignore_quoted_literals(self):
        source = 'status = { "$amount" } { $count } { $name }\n'
        reordered = "status = { $name } { $count }"
        self.assertEqual(self.check(source, {"de-DE": reordered}), "")
        with self.assertRaisesRegex(ValueError, "de-DE/status: variables"):
            self.check(source, {"de-DE": reordered + " { $count }"})

    def test_chinese_punctuation_and_escaped_literals(self):
        for text in ("使用「引号」", "句末。 空格", "括号(value)"):
            with self.assertRaisesRegex(ValueError, "app/zh-CN/label"):
                self.check('label = { "' + text + '" }')
        self.assertEqual(validator["literal_text"](r'{ "A\u000A\"B\"\\u000A" }'), 'A\n"B"\\u000A')

    def test_review_warnings_are_nonblocking(self):
        source = "item-description = 这是一句缺少句号的说明\nerror-first = 保存失败\nerror-second = 保存失败\n"
        english = source.replace("保存失败", "Write failed", 1).replace("保存失败", "Save failed")
        warnings = self.check(source, {"en-US": english})
        self.assertIn("item-description", warnings)
        self.assertIn("error-first, error-second", warnings)


class RustReferences(unittest.TestCase):
    def test_arrays_and_attributes_do_not_end_test_items(self):
        source = """
            #[cfg(test)] const IDS: [&str; 1] = ["test-only"];
            #[test] #[ignore] fn check(input: [u8; 2]) { assert_eq!(input, [0; 2]); }
            #[cfg(test)] mod tests;
            const LIVE: &str = "production";
        """
        code, masked = validator["mask_rust"](source)
        self.assertEqual(validator["strip_test_items"](code, masked).strip(), 'const LIVE: &str = "production";')

    def test_nested_comments_literals_and_lifetimes(self):
        source = r"""
            // #[test] fn fake() { "comment-only" }
            fn lookup<'a>(s: &'a str) -> &'a str { s }
            #[cfg(test)] mod tests {
                /* } /* } */ "comment-only" */
                fn demo() { let _ = (r##"}"##, b'}', "test-only"); }
            }
            const URL: &str = "https://example.org/#[test]";
        """
        code, masked = validator["mask_rust"](source)
        self.assertEqual(len(source), len(masked))
        self.assertNotIn("comment-only", code)
        self.assertIn("test-only", code)
        production = validator["strip_test_items"](code, masked)
        self.assertNotIn("test-only", production)
        self.assertIn("lookup<'a>", production)
        self.assertIn("https://example.org/#[test]", production)

    def test_multiline_arguments_and_test_only_references(self):
        with TemporaryDirectory() as tmp:
            project = Path(tmp)
            (project / "locales").mkdir()
            (project / "src").mkdir()
            for language in validator["LANGUAGES"]:
                (project / "locales" / f"{language}.ftl").write_text(
                    "status = { $count } items\ntest-only = Example\n", encoding="utf-8"
                )
            path = project / "src" / "main.rs"
            source = """
                #[cfg(test)] mod checks { fn check() { i18n::text("test-only"); } }
                fn show() {
                    i18n::format(
                        "status",
                        &[(
                            "count", n.to_string(),
                        )],
                    );
                }
            """
            path.write_text(source, encoding="utf-8")
            output = StringIO()
            with redirect_stdout(output):
                validator["check"](project)
            self.assertIn("no literal reference found for test-only", output.getvalue())
            path.write_text(source.replace('"count"', '"arg0"'), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "incorrect arguments for status"):
                validator["check"](project)


if __name__ == "__main__":
    unittest.main()
