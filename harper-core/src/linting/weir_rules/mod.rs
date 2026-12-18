use super::LintGroup;
use crate::weir::WeirLinter;

/// Compile-time metadata describing a single `.weir` rule file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeirRuleMetadata {
    pub name: &'static str,
    pub relative_path: &'static str,
}

/// Compile-time metadata describing a directory of `.weir` files exposed as one rule group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeirGroupMetadata {
    pub name: &'static str,
    pub children: &'static [WeirRuleMetadata],
}

macro_rules! generate_boilerplate {
    (
        standalone: [$(($standalone_name:literal, $standalone_path:literal)),* $(,)?],
        groups: [$(($group_name:literal, [$(($child_name:literal, $child_path:literal)),* $(,)?])),* $(,)?],
    ) => {
        pub const STANDALONE_RULES: &[WeirRuleMetadata] = &[
            $(
                WeirRuleMetadata {
                    name: $standalone_name,
                    relative_path: $standalone_path,
                },
            )*
        ];

        pub const GROUPED_RULES: &[WeirGroupMetadata] = &[
            $(
                WeirGroupMetadata {
                    name: $group_name,
                    children: &[
                        $(
                            WeirRuleMetadata {
                                name: $child_name,
                                relative_path: $child_path,
                            },
                        )*
                    ],
                },
            )*
        ];

        pub fn lint_group() -> LintGroup {
            let mut group = LintGroup::default();

            // Standalone `.weir` files remain one public Harper rule each.
            $(
                add_weir_linter(
                    &mut group,
                    $standalone_name,
                    include_str!(concat!(env!("WEIR_RULE_DIR"), "/", $standalone_path)),
                );
            )*

            $(
                {
                    // A directory under `weir_rules` is exposed as a single public rule.
                    // Its children are regular Weir rules inside an inner LintGroup, so they
                    // run independently while the outer configuration only sees `$group_name`.
                    let mut grouped_rule = LintGroup::default();

                    $(
                        add_weir_linter(
                            &mut grouped_rule,
                            $child_name,
                            include_str!(concat!(env!("WEIR_RULE_DIR"), "/", $child_path)),
                        );
                    )*

                    grouped_rule.set_all_rules_to(Some(true));
                    group.add($group_name, grouped_rule);
                }
            )*

            group.set_all_rules_to(Some(true));

            group
        }

        /// Add a Weir rule using its declared chunk/sentence scope.
        fn add_weir_linter(group: &mut LintGroup, name: &str, weir_code: &str) {
            let linter = WeirLinter::new(weir_code).unwrap();
            match linter.into_sentence_linter() {
                Ok(linter) => group.add_sentence_expr_linter(name, linter),
                Err(linter) => group.add_chunk_expr_linter(
                    name,
                    linter.into_chunk_linter().unwrap_or_else(|_| unreachable!()),
                ),
            };
        }

        #[cfg(test)]
        mod tests {
            use paste::paste;
            use crate::weir::tests::assert_passes_all;
            use crate::weir::WeirLinter;

            $(
                paste! {
                    #[test]
                    fn [<run_tests_in_ $standalone_name:snake >](){
                        let mut linter = WeirLinter::new(
                            include_str!(concat!(env!("WEIR_RULE_DIR"), "/", $standalone_path)),
                        ).unwrap();
                        assert_passes_all(&mut linter);
                    }
                }
            )*

            $(
                paste! {
                    #[test]
                    fn [<run_tests_in_ $group_name:snake >](){
                        $(
                            {
                                let mut linter = WeirLinter::new(
                                    include_str!(concat!(env!("WEIR_RULE_DIR"), "/", $child_path)),
                                ).unwrap();
                                assert_passes_all(&mut linter);
                            }
                        )*
                    }
                }
            )*
        }
    };
}

include!(env!("WEIR_RULE_LIST"));
