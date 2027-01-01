# Traits

Traits describe required public class methods:

```adamantium
trait Named { fun name() result:string; }

class Item(pub text:string) implements Named {
    fun __new__() {}
    pub fun name() result:string { result=self.text; }
}
```

The compiler checks that every implementation provides compatible method parameters and results.

A trait method with a body provides a default. Classes may override it with a public method of the same signature. The compiler specializes inherited bodies for the concrete receiver, so calls use ordinary class method dispatch. A class inheriting different defaults for the same name must declare its own implementation.

Declare supertraits with `trait Child:Parent+Other { ... }`. Parents must appear first. Implementing the child satisfies its parent bounds and requires their methods. Identical requirements inherited along multiple paths share one implementation.
