using System;
using System.Collections;
using System.Collections.Generic;
using System.Reflection;
using HarmonyLib;

namespace Swofty.Overcooked2.Core
{
    internal static class R
    {
        private static readonly Dictionary<string, Type> types = new Dictionary<string, Type>();

        internal static Type T(string name)
        {
            Type t;
            lock (types)
            {
                if (types.TryGetValue(name, out t))
                {
                    return t;
                }
            }
            t = AccessTools.TypeByName(name);
            lock (types)
            {
                types[name] = t;
            }
            return t;
        }

        internal static Type Need(string name)
        {
            Type t = T(name);
            if (t == null)
            {
                throw new MissingMemberException("the game has no type " + name);
            }
            return t;
        }

        internal static object Get(object target, string name)
        {
            Type type = target.GetType();
            FieldInfo f = AccessTools.Field(type, name);
            if (f != null)
            {
                return f.GetValue(target);
            }
            PropertyInfo p = AccessTools.Property(type, name);
            if (p != null)
            {
                return p.GetValue(target, null);
            }
            throw new MissingMemberException(type.Name, name);
        }

        internal static void Set(object target, string name, object value)
        {
            Type type = target.GetType();
            FieldInfo f = AccessTools.Field(type, name);
            if (f != null)
            {
                f.SetValue(target, value);
                return;
            }
            PropertyInfo p = AccessTools.Property(type, name);
            if (p != null)
            {
                p.SetValue(target, value, null);
                return;
            }
            throw new MissingMemberException(type.Name, name);
        }

        internal static object SGet(Type type, string name)
        {
            FieldInfo f = AccessTools.Field(type, name);
            if (f != null)
            {
                return f.GetValue(null);
            }
            PropertyInfo p = AccessTools.Property(type, name);
            if (p != null)
            {
                return p.GetValue(null, null);
            }
            throw new MissingMemberException(type.Name, name);
        }

        internal static void SSet(Type type, string name, object value)
        {
            FieldInfo f = AccessTools.Field(type, name);
            if (f != null)
            {
                f.SetValue(null, value);
                return;
            }
            PropertyInfo p = AccessTools.Property(type, name);
            if (p != null)
            {
                p.SetValue(null, value, null);
                return;
            }
            throw new MissingMemberException(type.Name, name);
        }

        internal static object Call(object target, string name, params object[] args)
        {
            MethodInfo m = Method(target.GetType(), name, args);
            return m.Invoke(target, args);
        }

        internal static object SCall(Type type, string name, params object[] args)
        {
            MethodInfo m = Method(type, name, args);
            return m.Invoke(null, args);
        }

        private static MethodInfo Method(Type type, string name, object[] args)
        {
            foreach (MethodInfo m in AccessTools.GetDeclaredMethods(type))
            {
                if (m.Name == name && m.GetParameters().Length == args.Length)
                {
                    return m;
                }
            }
            for (Type b = type.BaseType; b != null; b = b.BaseType)
            {
                foreach (MethodInfo m in AccessTools.GetDeclaredMethods(b))
                {
                    if (m.Name == name && m.GetParameters().Length == args.Length)
                    {
                        return m;
                    }
                }
            }
            throw new MissingMethodException(type.Name, name);
        }

        internal static object Enum(string type, string value)
        {
            return System.Enum.Parse(Need(type), value);
        }

        internal static object Clone(object o)
        {
            MethodInfo m = typeof(object).GetMethod("MemberwiseClone", BindingFlags.Instance | BindingFlags.NonPublic);
            return m.Invoke(o, null);
        }

        internal static List<object> List(object enumerable)
        {
            List<object> list = new List<object>();
            IEnumerable e = enumerable as IEnumerable;
            if (e != null)
            {
                foreach (object o in e)
                {
                    list.Add(o);
                }
            }
            return list;
        }
    }
}
