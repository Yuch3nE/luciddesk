"""Regression checks for Rust message-reference scanning."""
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
import runpy
from tempfile import TemporaryDirectory
import unittest


validator = runpy.run_path(str(Path(__file__).with_name("check-locales.py")))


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
