mod assembly;
mod classes;
mod control_flow;
mod entry;
mod expressions;
mod functions;
mod lists;
mod operators;
mod runtime_calls;
mod runtime_selection;
mod standalone;
mod statements;

pub use entry::{assembly_entry, assembly_entry_owned};
pub use standalone::assembly as standalone_assembly;

use adamantium_ir::typed::{
    ArithmeticOperator as Operator, ComparisonOperator as Comparison, LogicalOperator,
};

use crate::{
    typed::{ClassInfo, Expression, Function, Instruction, Kind, PackageFunction, Program},
    types::Type,
};

pub(super) struct Generator {
    pub(super) optimize: bool,
    pub(super) ownership: bool,
    pub(super) cloning_rvalue: bool,
    pub(super) borrowed_class_roots: std::collections::HashSet<usize>,
    pub(super) independent_field_owners: std::collections::HashSet<usize>,
    pub(super) replaceable_lists: std::collections::HashSet<usize>,
    pub(super) function_owner: Option<usize>,
    pub(super) branch_promotions: std::collections::HashMap<usize, Vec<usize>>,
    pub(super) try_promotions: std::collections::HashMap<usize, Vec<usize>>,
    pub(super) owned_loops: Vec<Option<usize>>,
    pub(super) exclusive_calls: crate::typed::aom::ExclusiveCalls,
    pub(super) shared_calls: crate::typed::aom::SharedCalls,
    pub(super) async_image: Vec<u8>,
    pub(super) text: String,
    pub(super) data: Vec<Vec<u8>>,
    pub(super) next_slot: usize,
    pub(super) max_slot: usize,
    pub(super) class_sizes: Vec<usize>,
    pub(super) enum_layouts: Vec<Vec<Vec<Type>>>,
    pub(super) classes: Vec<ClassInfo>,
    pub(super) next_label: usize,
    pub(super) loop_stack: Vec<(String, String)>,
    pub(super) error_targets: Vec<String>,
    pub(super) current_function_name: String,
    pub(super) current_function_types: Vec<Type>,
    pub(super) package_functions: std::collections::HashMap<String, PackageFunction>,
}
pub(super) fn memory(slot: usize, offset: usize) -> String {
    format!("[rbp - {}]", (slot + 1) * 16 - offset)
}

impl Generator {
    pub(super) fn store_owned(&mut self, slot: usize) {
        if self.ownership && self.replaceable_lists.contains(&slot) {
            let incoming = self.save();
            self.load(self.function_owner.expect("function allocation scope"));
            self.emit(format!("    mov rcx, rax\n    lea rdx, {}\n    lea r8, {}\n    mov r9d, {}\n    call ad_owned_list_store", memory(slot, 0), memory(incoming, 0), self.current_function_types[slot].id()));
        } else {
            self.store(slot);
        }
    }
    pub(super) fn owned_block(&mut self, body: &[Instruction], function: &Function) {
        let owner = self.owned_enter();
        self.instructions(body, function);
        if let Some(owner) = owner {
            for slot in self
                .branch_promotions
                .get(&(body.as_ptr() as usize))
                .cloned()
                .unwrap_or_default()
            {
                self.load(owner);
                self.emit(format!(
                    "    mov rcx, rax\n    lea rdx, {}\n    mov r8d, {}\n    call ad_owned_return_typed",
                    memory(slot, 0), self.current_function_types[slot].id()
                ));
            }
        }
        self.owned_leave_checked(owner);
    }
    pub(super) fn contain_loaded(&mut self, ty: Type) {
        if self.ownership {
            let value = self.save();
            self.emit(format!(
                "    lea rcx, {}\n    mov edx, {}\n    call ad_owned_contain",
                memory(value, 0),
                ty.id()
            ));
            self.load(value);
        }
    }
    pub(super) fn owned_enter(&mut self) -> Option<usize> {
        if !self.ownership {
            return None;
        }
        self.emit("    call ad_owned_enter\n    xor edx, edx");
        Some(self.save())
    }
    pub(super) fn owned_leave_checked(&mut self, marker: Option<usize>) {
        self.owned_leave(marker);
        if marker.is_some() {
            let error = self.error_target().to_owned();
            self.emit(format!(
                "    call ad_has_error\n    test eax, eax\n    jnz {error}"
            ));
        }
    }
    pub(super) fn owned_leave(&mut self, marker: Option<usize>) {
        if let Some(marker) = marker {
            self.load(marker);
            self.emit("    mov rcx, rax\n    call ad_owned_leave");
        }
    }
}
