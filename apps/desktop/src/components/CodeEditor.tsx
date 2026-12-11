import { completeFromList } from "@codemirror/autocomplete";
import { python } from "@codemirror/lang-python";
import { PostgreSQL, sql, type SQLNamespace } from "@codemirror/lang-sql";
import { oneDark } from "@codemirror/theme-one-dark";
import { basicSetup, EditorView } from "codemirror";
import { forwardRef, useEffect, useImperativeHandle, useRef } from "react";
import type { AutocompleteSchema } from "@/lib/types";
import { cn } from "@/lib/utils";

export interface CodeEditorHandle {
  /** Insert text at the cursor (replacing the selection) and focus. */
  insert: (text: string) => void;
  focus: () => void;
  /** Current selection text, or empty string. */
  getSelection: () => string;
}

interface Props {
  value: string;
  onChange: (value: string) => void;
  language: "sql" | "python" | "shell";
  isDark: boolean;
  /** Called on ⌘/Ctrl + Enter. */
  onRun?: () => void;
  schema?: AutocompleteSchema | null;
  className?: string;
  placeholder?: string;
}

function appTheme(isDark: boolean) {
  return EditorView.theme(
    {
      "&": { height: "100%", backgroundColor: "var(--panel)", color: "var(--fg)", fontSize: "12.5px" },
      ".cm-scroller": { fontFamily: "var(--font-mono)", lineHeight: "1.6" },
      ".cm-gutters": { backgroundColor: "var(--subtle)", color: "var(--faint)", borderRight: "1px solid var(--line)" },
      ".cm-activeLineGutter": { backgroundColor: "var(--hover)", color: "var(--muted)" },
      ".cm-activeLine": { backgroundColor: isDark ? "rgb(255 255 255 / 0.03)" : "rgb(0 0 0 / 0.025)" },
      "&.cm-focused": { outline: "none" },
      ".cm-tooltip": { backgroundColor: "var(--elevated)", border: "1px solid var(--line)", borderRadius: "6px" },
      // Solid accent keeps white text above 4.5:1 in both themes (the plain
      // accent is a light tint in dark mode).
      ".cm-tooltip-autocomplete > ul > li[aria-selected]": {
        backgroundColor: "var(--accent-solid)",
        color: "var(--accent-fg)",
      },
      ".cm-tooltip-autocomplete > ul > li[aria-selected] .cm-completionDetail": { color: "var(--accent-fg)", opacity: "0.8" },
      ".cm-content": { caretColor: "var(--accent)" },
    },
    { dark: isDark },
  );
}

function sqlExtension(schema?: AutocompleteSchema | null) {
  const ns: SQLNamespace = {};
  for (const t of schema?.tables ?? []) {
    ns[t.name] = t.columns.map((c) => ({ label: c.name, type: "property", detail: c.data_type }));
  }
  const lang = sql({ dialect: PostgreSQL, schema: ns, upperCaseKeywords: true });
  const extras = [
    ...(schema?.functions ?? []).map((f) => ({ label: f, type: "function", boost: -1 })),
    ...(schema?.keywords ?? []).map((k) => ({ label: k.toUpperCase(), type: "keyword", boost: -2 })),
  ];
  return extras.length ? [lang, lang.language.data.of({ autocomplete: completeFromList(extras) })] : [lang];
}

/** CodeMirror 6 editor; recreated when language/theme/schema change (doc is preserved). */
export const CodeEditor = forwardRef<CodeEditorHandle, Props>(function CodeEditor(
  { value, onChange, language, isDark, onRun, schema, className, placeholder },
  ref,
) {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const onChangeRef = useRef(onChange);
  const onRunRef = useRef(onRun);
  const valueRef = useRef(value);
  onChangeRef.current = onChange;
  onRunRef.current = onRun;

  useImperativeHandle(ref, () => ({
    insert: (text: string) => {
      const view = viewRef.current;
      if (!view) return;
      const { from, to } = view.state.selection.main;
      view.dispatch({ changes: { from, to, insert: text }, selection: { anchor: from + text.length } });
      view.focus();
    },
    focus: () => viewRef.current?.focus(),
    getSelection: () => {
      const view = viewRef.current;
      if (!view) return "";
      const { from, to } = view.state.selection.main;
      return view.state.sliceDoc(from, to);
    },
  }));

  useEffect(() => {
    if (!hostRef.current) return;
    const langExt = language === "sql" ? sqlExtension(schema) : language === "python" ? [python()] : [];
    const view = new EditorView({
      doc: valueRef.current,
      parent: hostRef.current,
      extensions: [
        basicSetup,
        ...langExt,
        ...(isDark ? [oneDark] : []),
        appTheme(isDark),
        EditorView.lineWrapping,
        EditorView.contentAttributes.of({ "aria-label": placeholder ?? `${language} editor`, spellcheck: "false" }),
        EditorView.domEventHandlers({
          keydown: (e) => {
            if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
              e.preventDefault();
              onRunRef.current?.();
              return true;
            }
            return false;
          },
        }),
        EditorView.updateListener.of((u) => {
          if (u.docChanged) {
            const text = u.state.doc.toString();
            valueRef.current = text;
            onChangeRef.current(text);
          }
        }),
      ],
    });
    viewRef.current = view;
    return () => {
      view.destroy();
      viewRef.current = null;
    };
  }, [language, isDark, schema, placeholder]);

  // External value changes (tab switch, history load).
  useEffect(() => {
    const view = viewRef.current;
    if (!view || value === valueRef.current) return;
    valueRef.current = value;
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: value } });
  }, [value]);

  return <div ref={hostRef} className={cn("h-full min-h-0 overflow-hidden", className)} />;
});
